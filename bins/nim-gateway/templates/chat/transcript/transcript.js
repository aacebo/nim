customElements.define("nim-chat-transcript", class extends HTMLElement {
    constructor() {
        super();
        this.followLatest = true;
        this.scrollPosition = 0;
        this.expandedThinking = new Set();
        this.renderedMessages = new WeakMap();
        this.widgets = new Map();

        this.addEventListener("scroll", (event) => {
            const scroll = event.target;
            if (!scroll.classList.contains("chat-scroll") || this.querySelector("#chat-transcript").hidden) return;

            this.scrollPosition = scroll.scrollTop;
            this.followLatest = scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop < 16;
            scroll.classList.toggle("has-earlier-messages", scroll.scrollTop > 0);
            if (scroll.scrollTop < 16) this.dispatchEvent(new CustomEvent("nim-chat-history", { bubbles: true }));
        }, true);
        this.resizeObserver = new ResizeObserver(() => {
            const chatTranscript = this.querySelector("#chat-transcript");
            const chatScroll = this.querySelector(".chat-scroll");
            this.fitScrollViewport();
            if (!chatTranscript || !chatScroll || chatTranscript.hidden || !this.followLatest) return;
            chatScroll.scrollTop = chatScroll.scrollHeight;
            this.scrollPosition = chatScroll.scrollTop;
            chatScroll.classList.toggle("has-earlier-messages", chatScroll.scrollTop > 0);
        });
    }

    connectedCallback() {
        const chatTranscript = this.querySelector("#chat-transcript");
        const chatMessageList = this.querySelector("#chat-messages");
        if (chatTranscript) this.resizeObserver.observe(chatTranscript);
        if (chatMessageList) this.resizeObserver.observe(chatMessageList);
    }

    disconnectedCallback() {
        this.resizeObserver.disconnect();
    }

    fitScrollViewport() {
        const chatTranscript = this.querySelector("#chat-transcript");
        const chatScroll = this.querySelector(".chat-scroll");
        const chatHistoryStatus = this.querySelector("#chat-history-status");
        if (!chatTranscript || !chatScroll || chatTranscript.hidden) return;
        const height = Math.max(0, chatTranscript.getBoundingClientRect().height - chatHistoryStatus.getBoundingClientRect().height);
        const value = `${height}px`;
        if (chatScroll.style.height !== value) chatScroll.style.height = value;
    }

    messageText(content) {
        if (typeof content === "string") return content;
        if (Array.isArray(content)) return content.map((item) => this.messageText(item)).filter(Boolean).join("");
        switch (content?.type) {
            case "text": return content.text;
            case "url": return content.url;
            case "json": return JSON.stringify(content.json);
            case "thinking": return "";
            case "artifact": return "";
            case "widget": return "";
            default: return "Message content";
        }
    }

    renderMarkdown(content) {
        const renderer = new marked.Renderer();
        renderer.html = () => "";
        return DOMPurify.sanitize(marked.parse(content, { gfm: true, renderer }));
    }

    messageArtifacts(artifacts) {
        return Array.isArray(artifacts) ? artifacts : [];
    }

    messageOrder(message) {
        const timestamp = message.created_at.replace(/(?:\.(\d+))?Z$/, (_, fraction = "") => `.${fraction.padEnd(9, "0")}Z`);
        return `${timestamp} ${message.id}`;
    }

    messageTimestamp(value) {
        const date = new Date(value);
        if (Number.isNaN(date.valueOf())) return value;
        const today = new Date();
        const isToday = date.getFullYear() === today.getFullYear()
            && date.getMonth() === today.getMonth()
            && date.getDate() === today.getDate();
        return date.toLocaleString([], isToday
            ? { hour: "numeric", minute: "2-digit" }
            : { month: "short", day: "numeric" });
    }

    toolMessage(name, status) {
        if (name === "date_time") {
            switch (status) {
                case "Completed": return "Checked the current date and time";
                case "Running": return "Checking the current date and time";
                case "Failed": return "Failed to check the current date and time";
                default: return "Result unavailable: current date and time";
            }
        }

        const action = typeof name === "string" ? name.replaceAll("_", " ") : "tool";

        switch (status) {
            case "Completed": return `Used ${action}`;
            case "Running": return `Using ${action}`;
            case "Failed": return `Failed to use ${action}`;
            default: return `Result unavailable: ${action}`;
        }
    }

    toolIcon(name) {
        switch (name) {
            case "date_time": return '<circle cx="12" cy="12" r="9"></circle><path d="M12 7v5l3 2"></path>';
            default: return '<path d="M14.5 6.5a4 4 0 0 0-5 5L4 17l3 3 5.5-5.5a4 4 0 0 0 5-5l-2.5 2-2-2z"></path>';
        }
    }

    toolSteps(steps, includeThinking = false, active = false) {
        const list = document.createElement("div");
        list.className = "chat-tool-steps";
        const results = new Map(steps.filter((step) => step?.role === "tool").map((step) => [step.tool_call_id, step.content]));

        for (const step of steps) {
            if (includeThinking && step?.role === "agent" && Array.isArray(step.content)) {
                for (const part of step.content) {
                    if (part?.type !== "thinking" || !part.thinking) continue;
                    const reasoning = document.createElement("div");
                    reasoning.className = "chat-message-text";
                    reasoning.innerHTML = this.renderMarkdown(part.thinking.replaceAll("<", "&lt;"));
                    list.append(reasoning);
                }
            }

            for (const call of step?.tool_calls || []) {
                const row = document.createElement("div");
                const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                const label = document.createElement("span");
                const result = results.get(call.id);
                const text = typeof result === "string" ? result : this.messageText(result);
                const failed = results.has(call.id) && text.startsWith("Tool failed:");
                const status = !results.has(call.id) ? active ? "Running" : "Result unavailable"
                    : failed ? "Failed" : "Completed";

                row.className = "chat-tool-step";
                icon.setAttribute("viewBox", "0 0 24 24");
                icon.setAttribute("aria-hidden", "true");
                icon.innerHTML = this.toolIcon(call.name);
                label.textContent = this.toolMessage(call.name, status);
                row.append(icon, label);
                list.append(row);
            }
        }

        return list;
    }

    thinkingDetails(key) {
        const details = document.createElement("details");
        const summary = document.createElement("summary");
        details.className = "chat-message-thinking";
        details.open = this.expandedThinking.has(key);
        summary.textContent = "Thinking";
        summary.addEventListener("click", () => {
            if (details.open) this.expandedThinking.delete(key);
            else this.expandedThinking.add(key);
        });
        details.append(summary);

        return details;
    }

    activityRow(activity, steps = []) {
        const row = document.createElement("li");
        const label = document.createElement("span");

        row.className = "chat-activity";
        row.classList.toggle("is-active", activity.active);
        label.className = "chat-activity-label";
        label.textContent = activity.active ? activity.elapsed ? `Working for ${activity.elapsed}` : "Working…"
            : `Worked for ${activity.elapsed}`;
        row.append(label);

        if (steps.length) {
            const details = this.thinkingDetails(activity.messageId);
            details.append(this.toolSteps(steps, true, activity.active));
            row.append(details);
        }

        if (activity.active) {
            const bubble = document.createElement("div");
            const first = document.createElement("span");
            const second = document.createElement("span");
            bubble.className = "chat-message-bubble chat-message-loading";
            bubble.style.setProperty("--loading-elapsed", `${activity.startedAt - Date.now()}ms`);
            bubble.setAttribute("role", "status");
            bubble.setAttribute("aria-label", "Generating response");
            bubble.append(first, second);
            row.append(bubble);
        }

        return row;
    }

    updateActivity(activity) {
        const label = this.querySelector(".chat-activity.is-active .chat-activity-label");

        if (label && activity?.active) label.textContent = activity.elapsed ? `Working for ${activity.elapsed}` : "Working…";
    }

    render({ open, chatMessages, historyLoading, historyError, activity, sendWidgetMessage }) {
        const chatTranscript = this.querySelector("#chat-transcript");
        const chatScroll = this.querySelector(".chat-scroll");
        const chatMessageList = this.querySelector("#chat-messages");
        const chatHistoryStatus = this.querySelector("#chat-history-status");
        const wasHidden = chatTranscript.hidden;

        if (!wasHidden) {
            this.scrollPosition = chatScroll.scrollTop;
            this.followLatest = chatScroll.scrollHeight - chatScroll.clientHeight - chatScroll.scrollTop < 16;
        }

        chatTranscript.hidden = !open || chatMessages.size === 0 && !activity;

        if (chatTranscript.hidden) {
            return;
        }

        const ordered = [...chatMessages.values()].sort((a, b) => this.messageOrder(a).localeCompare(this.messageOrder(b)));
        const steps = new Map();
        for (const message of ordered) {
            if (!message.reply_to_id || !(message.content?.role === "tool" || message.content?.tool_calls?.length)) continue;
            if (!steps.has(message.reply_to_id)) steps.set(message.reply_to_id, []);
            steps.get(message.reply_to_id).push(message.content);
        }
        const visible = ordered.filter((message) => message.content?.role !== "tool" && !message.content?.tool_calls?.length);
        const replies = new Map();
        for (const message of visible) {
            if (message.content?.role !== "agent" || !message.reply_to_id || !chatMessages.has(message.reply_to_id)) continue;
            if (!replies.has(message.reply_to_id)) replies.set(message.reply_to_id, []);
            replies.get(message.reply_to_id).push(message);
        }
        const messages = [];
        const seen = new Set();
        const appendMessage = (message) => {
            if (seen.has(message.id)) return;
            seen.add(message.id);
            messages.push(message);
            for (const reply of replies.get(message.id) || []) appendMessage(reply);
        };
        for (const message of visible) {
            if (!message.reply_to_id || !replies.get(message.reply_to_id)?.includes(message)) appendMessage(message);
        }
        for (const message of visible) appendMessage(message);
        const rows = document.createDocumentFragment();

        for (const message of messages) {
            const row = document.createElement("li");
            const body = document.createElement("div");
            const bubble = document.createElement("div");
            const metadata = document.createElement("div");
            const timestamp = document.createElement("time");
            const actions = document.createElement("div");
            const messageContent = message.content?.content;
            const content = this.messageText(messageContent);
            const thinking = Array.isArray(messageContent)
                ? messageContent.filter((part) => part?.type === "thinking" && part.thinking)
                    .map((part) => part.thinking.replace(/<\/?(?:think|tool_response)>/g, ""))
                    .filter((text) => text.trim()).join("\n\n")
                : "";
            let rendered = this.renderedMessages.get(message);
            if (!rendered) {
                rendered = { content: this.renderMarkdown(content), thinking: thinking ? this.renderMarkdown(thinking.replaceAll("<", "&lt;")) : "" };
                this.renderedMessages.set(message, rendered);
            }
            const isUser = message.content?.role === "user";
            row.className = isUser ? "chat-message-user" : "chat-message-agent";
            body.className = "chat-message-body";
            bubble.className = "chat-message-bubble";
            metadata.className = "chat-message-footer";
            timestamp.className = "chat-message-timestamp";
            timestamp.dateTime = message.created_at;
            timestamp.textContent = this.messageTimestamp(message.created_at);
            actions.className = "chat-message-actions";
            const copy = document.createElement("button");
            copy.type = "button";
            copy.setAttribute("aria-label", "Copy message");
            copy.title = "Copy message";
            copy.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="11" height="11" rx="2"></rect><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"></path></svg>';
            copy.addEventListener("click", () => { void navigator.clipboard?.writeText(content)?.catch(() => {}); });
            const inspect = document.createElement("button");
            inspect.type = "button";
            inspect.setAttribute("aria-label", "View message details");
            inspect.title = "View message details";
            inspect.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10.8" cy="10.8" r="5.8"></circle><path d="m15.2 15.2 4.3 4.3"></path></svg>';
            inspect.addEventListener("click", () => this.dispatchEvent(new CustomEvent("nim-message-inspect", { bubbles: true, detail: { id: message.id, trigger: inspect } })));
            actions.append(copy, inspect);
            metadata.append(timestamp, actions);
            const parts = Array.isArray(messageContent) ? messageContent : [messageContent];
            const hasWidgets = parts.some((part) => part?.type === "widget");
            let pending = "";
            const appendText = () => {
                if (!pending) return;
                const text = document.createElement("div");
                text.className = "chat-message-text";
                text.innerHTML = hasWidgets ? this.renderMarkdown(pending) : rendered.content;
                for (const link of text.querySelectorAll("a")) {
                    link.target = "_blank";
                    link.rel = "noopener noreferrer";
                }
                bubble.append(text);
                pending = "";
            };
            parts.forEach((part, index) => {
                if (part?.type !== "widget") {
                    pending += this.messageText(part) || "";
                    return;
                }
                appendText();
                const key = `${message.chat_id}:${message.id}:${index}`;
                const signature = JSON.stringify(part);
                let entry = this.widgets.get(key);
                if (!entry || entry.signature !== signature) {
                    const widget = document.createElement("nim-widget");
                    widget.configure(part, { send: (value, replyTo) => sendWidgetMessage(value, replyTo) });
                    entry = { widget, signature };
                    this.widgets.set(key, entry);
                }
                bubble.append(entry.widget);
            });
            appendText();
            const attachments = this.messageArtifacts(message.artifacts);
            if (attachments.length && window.nimArtifact) body.append(window.nimArtifact.list(attachments));
            const toolSteps = !isUser && message.reply_to_id
                && messages.find((item) => item.content?.role === "agent" && item.reply_to_id === message.reply_to_id)?.id === message.id
                ? steps.get(message.reply_to_id) || [] : [];
            if (thinking || toolSteps.length) {
                const details = this.thinkingDetails(message.reply_to_id || message.id);
                const reasoning = document.createElement("div");
                reasoning.className = "chat-message-text";
                reasoning.innerHTML = rendered.thinking;
                for (const link of reasoning.querySelectorAll("a")) {
                    link.target = "_blank";
                    link.rel = "noopener noreferrer";
                }
                if (reasoning.textContent.trim() || reasoning.querySelector("img")) details.append(reasoning);
                if (toolSteps.length) details.append(this.toolSteps(toolSteps));
                body.append(details);
            }
            if (bubble.childNodes.length) body.append(bubble);
            body.append(metadata);
            row.append(body);
            rows.append(row);
            if (activity?.messageId === message.id) rows.append(this.activityRow(activity, messages.some((item) => item.content?.role === "agent" && item.reply_to_id === message.id) ? [] : steps.get(message.id) || []));
            else if (isUser && steps.get(message.id)?.length && !messages.some((item) => item.content?.role === "agent" && item.reply_to_id === message.id)) {
                const activity = document.createElement("li");
                const details = this.thinkingDetails(message.id);
                activity.className = "chat-activity";
                details.append(this.toolSteps(steps.get(message.id), true));
                activity.append(details);
                rows.append(activity);
            }
        }

        if (activity && !activity.messageId) rows.append(this.activityRow(activity));

        chatMessageList.replaceChildren(rows);
        chatHistoryStatus.textContent = historyLoading ? "Loading history…"
            : historyError ? "Unable to load chat history." : "";
        const restoreScroll = () => {
            this.fitScrollViewport();
            chatScroll.scrollTop = this.followLatest ? chatScroll.scrollHeight : this.scrollPosition;
            this.scrollPosition = chatScroll.scrollTop;
            chatScroll.classList.toggle("has-earlier-messages", chatScroll.scrollTop > 0);
        };
        restoreScroll();
        requestAnimationFrame(() => {
            requestAnimationFrame(() => {
                if (!chatTranscript.hidden) restoreScroll();
            });
        });
    }
});
