customElements.define("nim-chat-message", class extends HTMLElement {
    render(transcript, { message, previous, activity, tasksFor, steps, chatMessages, sendWidgetMessage }) {
        this.transcript = transcript;
        const row = document.createElement("li");
        const body = this;
        const bubble = document.createElement("div");
        const metadata = document.createElement("div");
        const timestamp = document.createElement("time");
        const actions = document.createElement("div");
        const messageContent = message.content?.content;
        const content = this.transcript.messageText(messageContent);
        const streaming = Array.isArray(message.stream_rounds);
        let rendered = this.transcript.renderedMessages.get(message);
        if (!rendered) {
            rendered = { content: content && !streaming ? this.transcript.renderMarkdown(content) : "" };
            this.transcript.renderedMessages.set(message, rendered);
        }
        const isUser = message.content?.role === "user";
        row.className = isUser ? "chat-message-user" : "chat-message-agent";
        if (!isUser && message.reply_to_id && !streaming) row.dataset.responseId = message.id;
        body.className = "chat-message-body";
        bubble.className = "chat-message-bubble";
        metadata.className = "chat-message-footer";
        timestamp.className = "chat-message-timestamp";
        timestamp.dateTime = message.created_at;
        timestamp.textContent = this.transcript.messageTimestamp(message.created_at);
        actions.className = "chat-message-actions";
        const copy = document.createElement("button");
        copy.type = "button";
        copy.setAttribute("aria-label", "Copy message");
        copy.title = "Copy message";
        copy.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8" y="8" width="11" height="11" rx="2"></rect><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"></path></svg>';
        copy.addEventListener("click", () => {
            const text = copy.closest(".chat-message-agent, .chat-message-user")?.querySelector(".chat-message-bubble > .chat-message-text");
            void navigator.clipboard?.writeText(text?.streamingMarkdown?.source ?? content)?.catch(() => {});
        });
        const inspect = document.createElement("button");
        inspect.type = "button";
        inspect.setAttribute("aria-label", "View message details");
        inspect.title = "View message details";
        inspect.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10.8" cy="10.8" r="5.8"></circle><path d="m15.2 15.2 4.3 4.3"></path></svg>';
        inspect.addEventListener("click", () => this.transcript.dispatchEvent(new CustomEvent("nim-message-inspect", { bubbles: true, detail: { id: message.id, trigger: inspect } })));
        actions.append(copy, inspect);

        const emotions = message.content?.role === "agent" && Array.isArray(message.annotations)
            ? message.annotations.filter((annotation) => annotation.type === "label" && ["sad", "angry", "happy"].includes(annotation.label))
            : [];
        const distinctEmotions = [...new Set(emotions.map((emotion) => emotion.label))];

        if (distinctEmotions.length) {
            const emotion = document.createElement("button");
            const face = distinctEmotions.length > 1 ? "neutral" : distinctEmotions[0];
            const mouths = { sad: "M8 16q4-4 8 0", angry: "M8 16q4-3 8 0", happy: "M8 13q4 6 8 0", neutral: "M8 15h8" };
            const eyes = face === "angry" ? "M7 8l3 1M17 8l-3 1M9 10h.01M15 10h.01" : "M9 9h.01M15 9h.01";

            emotion.type = "button";
            emotion.className = "chat-message-emotion";
            emotion.dataset.emotionId = message.id;
            emotion.setAttribute("aria-label", "Message emotions");
            emotion.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="9"></circle><path d="${eyes} ${mouths[face]}"></path></svg>`;
            emotion.addEventListener("pointerenter", (event) => {
                if (event.pointerType !== "touch") this.transcript.openEmotionPopover(emotion, emotions);
            });
            emotion.addEventListener("focus", () => {
                if (emotion.matches(":focus-visible")) this.transcript.openEmotionPopover(emotion, emotions);
            });
            actions.append(emotion);
        }

        metadata.append(timestamp, actions);
        const parts = Array.isArray(messageContent) ? messageContent : [messageContent];
        const hasWidgets = parts.some((part) => part?.type === "widget");
        let pending = "";
        const appendText = () => {
            if (!pending.trim()) return;
            const text = document.createElement("div");
            text.className = "chat-message-text";
            if (streaming && !hasWidgets) {
                text.streamingSource = pending;
                if (!previous?.row.querySelector(".chat-message-bubble > .chat-message-text")) this.transcript.renderStreamingMarkdown(text, pending);
            } else text.innerHTML = hasWidgets ? this.transcript.renderMarkdown(pending) : rendered.content;
            for (const link of text.querySelectorAll("a")) {
                link.target = "_blank";
                link.rel = "noopener noreferrer";
            }
            bubble.append(text);
            pending = "";
        };
        parts.forEach((part, index) => {
            if (part?.type !== "widget") {
                pending += this.transcript.messageText(part) || "";
                return;
            }
            appendText();
            const key = `${message.chat_id}:${message.id}:${index}`;
            const signature = JSON.stringify(part);
            let entry = this.transcript.widgets.get(key);
            if (!entry || entry.signature !== signature) {
                const widget = document.createElement("nim-widget");
                widget.configure(part, { send: (value, replyTo) => sendWidgetMessage(value, replyTo) });
                entry = { widget, signature };
                this.transcript.widgets.set(key, entry);
            }
            bubble.append(entry.widget);
        });
        appendText();
        const visibleText = [...bubble.querySelectorAll(".chat-message-text")].map((text) => text.textContent).join("").trim();
        if (message.content?.role === "agent" && message.stream_tool === undefined
            && !(activity?.active && activity.messageId === message.reply_to_id)
            && typeof message.summary === "string" && message.summary.trim() && Array.from(visibleText).length >= 600) {
            const details = document.createElement("details");
            const summary = document.createElement("summary");
            const panel = document.createElement("div");
            const section = document.createElement("section");
            const label = document.createElement("strong");
            const text = document.createElement("div");
            const button = document.createElement("button");
            details.className = "chat-message-summary-details";
            details.open = this.transcript.expandedSummaries.has(message.id);
            panel.className = "chat-message-summary-panel";
            section.className = "chat-message-summary";
            section.id = `chat-message-summary-${message.id}`;
            label.textContent = "Summary";
            text.innerHTML = this.transcript.renderMarkdown(message.summary);
            section.append(label, text);
            panel.append(section);
            details.append(summary, panel);
            button.type = "button";
            button.dataset.summaryId = message.id;
            button.setAttribute("aria-label", details.open ? "Hide message summary" : "Show message summary");
            button.setAttribute("aria-controls", section.id);
            button.setAttribute("aria-expanded", String(details.open));
            button.title = "Message summary";
            button.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 5h14M5 9h14M5 13h9M5 17h7"></path><path d="m16 16 2 2 3-4"></path></svg>';
            button.addEventListener("click", () => {
                const open = !this.transcript.expandedSummaries.has(message.id);
                if (open) this.transcript.expandedSummaries.add(message.id);
                else this.transcript.expandedSummaries.delete(message.id);
                button.setAttribute("aria-expanded", String(open));
                button.setAttribute("aria-label", open ? "Hide message summary" : "Show message summary");
                this.transcript.animateDisclosure(details, panel, open);
            });
            bubble.append(details);
            actions.append(button);
        }

        if (message.content?.role === "agent" && (visibleText || hasWidgets)) {
            const statistics = this.transcript.statisticsView(message);
            if (statistics) {
                bubble.append(statistics.details);
                actions.append(statistics.button);
            }
        }
        const attachments = this.transcript.messageArtifacts(message.artifacts);
        if (attachments.length && window.nimArtifact) body.append(window.nimArtifact.list(attachments));
        if (!isUser) {
            const run = activity?.messageId === message.reply_to_id ? activity : null;
            const taskSteps = tasksFor(message.id);
            const reasoning = Array.isArray(messageContent)
                ? messageContent.filter((part) => part?.type === "thinking").map((part) => part.thinking) : [];
            const history = steps.get(message.reply_to_id) || [];
            const status = run || { incomplete: !messageContent, elapsed: messageContent
                ? this.transcript.activityElapsed(message, chatMessages.get(message.reply_to_id)) : "" };
            const hasHistory = history.some((step) => step?.role === "agent" && Array.isArray(step.content)
                && step.content.some((part) => part?.type === "thinking" && part.thinking));

            const loadable = message.content?.role === "agent" && !!message.reply_to_id;
            if (run || taskSteps.length || reasoning.length || hasHistory || loadable || message.stream_tool !== undefined) {
                const activityId = message.reply_to_id || message.id;
                const previousDetails = previous?.row.querySelector(".chat-run-activity > details");
                const previousSteps = previousDetails?.dataset.activityId === activityId
                    ? previousDetails.querySelector(":scope > .chat-activity-panel > .chat-tool-steps") : null;
                body.append(this.transcript.activityView(activityId, status, taskSteps, history, reasoning, message.stream_tool, message.stream_rounds, previousSteps));
            }
        }

        if (bubble.childNodes.length) {
            body.append(bubble);
        }
        if (bubble.childNodes.length || attachments.length) body.append(metadata);
        row.append(body);
        return row;
    }
});
