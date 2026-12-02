customElements.define("nim-chat-transcript", class extends HTMLElement {
    constructor() {
        super();
        this.followLatest = true;
        this.scrollPosition = 0;
        this.expandedThinking = new Set();
        this.expandedTools = new Set();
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
        if (content === null || content === undefined) return "";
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

    activityElapsed(message, request) {
        try {
            const elapsed = localStorage.getItem(`nim.activity.elapsed.${message.id}`);
            if (elapsed) return elapsed;
        } catch {}

        if (message.version !== 1) return "";
        const start = Date.parse(request?.created_at || message.created_at);
        const created = Date.parse(message.created_at);
        const end = Date.parse(message.updated_at);
        if (!Number.isFinite(start) || !Number.isFinite(created) || !Number.isFinite(end) || end <= created || start > created) return "";
        const seconds = Math.max(1, Math.floor((end - start) / 1000));
        return seconds < 60 ? `${seconds}s` : `${Math.floor(seconds / 60)}m ${seconds % 60}s`;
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

    animateDisclosure(details, panel, open) {
        const height = details.open ? panel.getBoundingClientRect().height : 0;
        for (const animation of panel.getAnimations()) animation.cancel();

        if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
            details.open = open;
            details.classList.remove("is-collapsing");
            return;
        }

        details.open = true;
        details.classList.toggle("is-collapsing", !open);
        const animation = panel.animate(
            [{ height: `${height}px` }, { height: open ? `${panel.scrollHeight}px` : "0px" }],
            { duration: 200, easing: "cubic-bezier(0.32, 0.72, 0, 1)" },
        );
        animation.onfinish = () => {
            details.open = open;
            details.classList.remove("is-collapsing");
        };
    }

    toolSteps(tasks, steps = [], thinking = [], updates = []) {
        const list = document.createElement("div");
        const seenThinking = new Set();
        const seenTasks = new Set();
        const calls = new Map();
        list.className = "chat-tool-steps";

        for (const step of steps) {
            for (const call of step?.tool_calls || []) calls.set(call.id, call);
        }

        const appendThinking = (text) => {
            text = text?.replace(/<\/?(?:think|tool_response)>/g, "").trim();
            if (!text || seenThinking.has(text)) return;
            seenThinking.add(text);
            const reasoning = document.createElement("div");
            reasoning.className = "chat-activity-commentary chat-message-text";
            reasoning.innerHTML = this.renderMarkdown(text.replaceAll("<", "&lt;"));

            for (const link of reasoning.querySelectorAll("a")) {
                link.target = "_blank";
                link.rel = "noopener noreferrer";
            }

            list.append(reasoning);
        };
        const appendTask = (task) => {
            if (!task || seenTasks.has(task.id)) return;
            seenTasks.add(task.id);
            const call = calls.get(task.external_id);
            const output = task.output === null || task.output === undefined ? []
                : Array.isArray(task.output) ? task.output : [task.output];
            const hasInput = call?.args && Object.keys(call.args).length > 0;
            const expandable = hasInput || output.length > 0 || task.status === "error" && task.reason;
            const row = document.createElement(expandable ? "details" : "div");
            const header = document.createElement(expandable ? "summary" : "div");
            const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
            const label = document.createElement("span");
            const name = task.name.slice("tool.".length);
            row.className = "chat-tool-step";
            row.dataset.taskId = task.id;
            header.className = "chat-tool-step-header";
            icon.setAttribute("viewBox", "0 0 24 24");
            icon.setAttribute("aria-hidden", "true");
            icon.innerHTML = task.status === "error" ? '<path d="M6 6l12 12M18 6 6 18"></path>'
                : task.status === "complete" ? '<path d="m5 13 4 4L19 7"></path>'
                : '<circle cx="12" cy="12" r="8"></circle>';
            label.append(document.createTextNode(task.status === "error" ? "Failed tool: "
                : task.status === "complete" ? "Used tool: " : "Using tool: "));
            const title = document.createElement("strong");
            title.textContent = name;
            label.append(title);
            header.append(icon, label);

            if (expandable) {
                const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                chevron.classList.add("chat-activity-chevron");
                chevron.setAttribute("viewBox", "0 0 24 24");
                chevron.setAttribute("aria-hidden", "true");
                chevron.innerHTML = '<path d="m9 6 6 6-6 6"></path>';
                header.append(chevron);
            }

            row.append(header);

            if (expandable) {
                row.open = this.expandedTools.has(task.id);
                const content = document.createElement("div");
                content.className = "chat-tool-step-content";

                if (hasInput) {
                    const input = document.createElement("pre");
                    input.textContent = JSON.stringify(call.args);
                    content.append(input);
                }

                if (output.length || task.status === "error" && task.reason) {
                    const caption = document.createElement("span");
                    caption.textContent = task.status === "error" ? "Error:" : "Result:";
                    content.append(caption);
                    const result = document.createElement("pre");
                    result.textContent = task.status === "error" ? task.reason : output.map((part) => part?.type === "json"
                        ? JSON.stringify(part.json, null, 2) : part?.text || "").join("\n");
                    content.append(result);
                }

                const panel = document.createElement("div");
                panel.className = "chat-activity-panel";
                panel.append(content);
                row.append(panel);
                header.addEventListener("click", (event) => {
                    event.preventDefault();
                    const open = !this.expandedTools.has(task.id);
                    if (open) this.expandedTools.add(task.id);
                    else this.expandedTools.delete(task.id);
                    this.animateDisclosure(row, panel, open);
                });
            }

            list.append(row);
        };

        for (const step of steps) {
            if (step?.role !== "agent") continue;

            for (const part of Array.isArray(step.content) ? step.content : []) {
                if (part?.type === "thinking") appendThinking(part.thinking);
            }

            for (const call of step.tool_calls || []) appendTask(tasks.find((task) => task.external_id === call.id));
        }

        for (const text of thinking) appendThinking(text);
        for (const update of updates) appendThinking(update.text);
        for (const task of tasks) appendTask(task);

        return list;
    }

    activityView(key, activity, tasks = [], steps = [], thinking = []) {
        const updates = activity?.updates || [];
        const entries = this.toolSteps(tasks, steps, thinking, updates);
        const active = activity?.active;
        const label = active ? "Working" : activity?.elapsed ? `Worked for ${activity.elapsed}`
            : activity?.incomplete ? "Incomplete" : "Completed";
        const container = document.createElement("div");
        container.className = "chat-run-activity";
        container.classList.toggle("is-active", !!active);

        if (entries.childNodes.length) {
            const details = document.createElement("details");
            const summary = document.createElement("summary");
            const status = document.createElement("span");
            const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
            const panel = document.createElement("div");
            details.open = this.expandedThinking.has(key);
            details.dataset.runId = key;
            summary.className = "chat-activity-label";
            status.textContent = label;
            chevron.classList.add("chat-activity-chevron");
            chevron.setAttribute("viewBox", "0 0 24 24");
            chevron.setAttribute("aria-hidden", "true");
            chevron.innerHTML = '<path d="m9 6 6 6-6 6"></path>';
            summary.append(chevron, status);
            panel.className = "chat-activity-panel";
            panel.append(entries);
            summary.addEventListener("click", (event) => {
                event.preventDefault();
                const open = !this.expandedThinking.has(key);
                if (open) this.expandedThinking.add(key);
                else this.expandedThinking.delete(key);
                this.animateDisclosure(details, panel, open);
            });
            details.append(summary, panel);
            container.append(details);

            if (active) {
                const latest = document.createElement("div");
                latest.className = "chat-activity-latest";
                const task = tasks.at(-1);
                latest.textContent = updates.at(-1)?.text || (task ? this.toolMessage(task.name.slice(5), task.status === "complete"
                    ? "Completed" : task.status === "error" ? "Failed" : "Running") : "");
                if (latest.textContent) container.append(latest);
            }
        } else {
            const status = document.createElement("span");
            status.className = "chat-activity-label";
            status.textContent = label;
            container.append(status);
        }

        return container;
    }

    activityRow(activity) {
        const row = document.createElement("li");
        row.className = "chat-activity";
        row.append(this.activityView(activity.messageId, activity));
        if (activity.active) row.append(this.loadingBubble(activity));
        return row;
    }

    loadingBubble(activity) {
        const bubble = document.createElement("div");
        bubble.className = "chat-message-bubble chat-message-loading";
        bubble.style.setProperty("--loading-elapsed", `${activity.startedAt - Date.now()}ms`);
        bubble.setAttribute("role", "status");
        bubble.setAttribute("aria-label", "Generating response");
        bubble.append(document.createElement("span"), document.createElement("span"));
        return bubble;
    }

    updateActivity(activity) {
        const label = this.querySelector(".chat-run-activity.is-active .chat-activity-label span, .chat-run-activity.is-active > .chat-activity-label");

        if (label && activity?.active) label.textContent = "Working";
    }

    render({ open, chatMessages, messageTasks, historyLoading, historyError, activity, sendWidgetMessage }) {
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

        const tasksFor = (id) => [...(chatMessages.has(id) ? messageTasks.get(id)?.values() || [] : [])]
            .filter((task) => task.name?.startsWith("tool."))
            .sort((a, b) => a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id));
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
            if (!isUser) {
                const run = activity?.messageId === message.reply_to_id ? activity : null;
                const taskSteps = tasksFor(message.id);
                const reasoning = Array.isArray(messageContent)
                    ? messageContent.filter((part) => part?.type === "thinking").map((part) => part.thinking) : [];
                const history = steps.get(message.reply_to_id) || [];
                const status = run || { incomplete: !messageContent, elapsed: messageContent
                    ? this.activityElapsed(message, chatMessages.get(message.reply_to_id)) : "" };
                const hasHistory = history.some((step) => step?.role === "agent" && Array.isArray(step.content)
                    && step.content.some((part) => part?.type === "thinking" && part.thinking));

                if (run || taskSteps.length || reasoning.length || hasHistory) {
                    body.append(this.activityView(message.reply_to_id || message.id, status, taskSteps, history, reasoning));
                }
            }
            if (!isUser && !messageContent && !(activity?.active && activity.messageId === message.reply_to_id)) {
                const text = document.createElement("div");
                text.className = "chat-message-text";
                text.textContent = "Response incomplete.";
                bubble.append(text);
            }

            const generating = !isUser && !messageContent && activity?.active && activity.messageId === message.reply_to_id;
            if (generating) {
                body.classList.add("is-generating");
                body.append(this.loadingBubble(activity));
            } else {
                if (bubble.childNodes.length) body.append(bubble);
                body.append(metadata);
            }
            row.append(body);
            rows.append(row);

            if (activity?.messageId === message.id
                && !messages.some((item) => item.content?.role === "agent" && item.reply_to_id === message.id)) {
                rows.append(this.activityRow(activity));
            }
        }

        if (activity && !activity.messageId) rows.append(this.activityRow(activity));

        const focused = document.activeElement?.closest("summary");
        const focusedTask = focused?.parentElement?.dataset.taskId;
        const focusedRun = focused?.parentElement?.dataset.runId;

        chatMessageList.replaceChildren(rows);

        if (focusedTask || focusedRun) {
            const target = [...chatMessageList.querySelectorAll("details")].find((detail) => focusedTask
                ? detail.dataset.taskId === focusedTask : detail.dataset.runId === focusedRun);
            target?.querySelector(":scope > summary")?.focus({ preventScroll: true });
        }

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
