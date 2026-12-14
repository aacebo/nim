customElements.define("nim-chat-activity", class extends HTMLElement {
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

    toolContent(key, value, json = false) {
        const wrapper = document.createElement("div");
        const content = document.createElement(json ? "div" : "pre");
        const button = document.createElement("button");
        const label = document.createElement("span");
        const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        const expanded = this.transcript.expandedToolContent.has(key);
        wrapper.className = "chat-tool-content";
        content.id = `chat-tool-content-${encodeURIComponent(key)}`;

        if (json) {
            if (!this.transcript.expandedToolJson.has(key)) this.transcript.expandedToolJson.set(key, new Set(["[]"]));
            content.className = "message-json-tree";
            content.tabIndex = 0;
            content.append(window.nimJsonTree.root(value, this.transcript.expandedToolJson.get(key), () => this.transcript.queueToolMeasurement(wrapper)));
        } else {
            content.textContent = value;
        }

        content.classList.toggle("is-expanded", expanded);
        button.type = "button";
        button.className = "chat-tool-expand";
        button.hidden = true;
        label.textContent = expanded ? "Show less" : "Show more";
        icon.setAttribute("viewBox", "0 0 24 24");
        icon.setAttribute("aria-hidden", "true");
        icon.innerHTML = '<path d="m6 9 6 6 6-6"></path>';
        button.append(label, icon);
        button.setAttribute("aria-controls", content.id);
        button.setAttribute("aria-expanded", String(expanded));
        wrapper.append(content, button);

        wrapper.measure = () => content.scrollHeight <= 240 && !this.transcript.expandedToolContent.has(key);
        wrapper.applyMeasurement = (hidden) => { button.hidden = hidden; };
        this.transcript.queueToolMeasurement(wrapper);
        button.addEventListener("click", () => {
            const open = !this.transcript.expandedToolContent.has(key);
            if (open) this.transcript.expandedToolContent.add(key);
            else this.transcript.expandedToolContent.delete(key);
            label.textContent = open ? "Show less" : "Show more";
            button.setAttribute("aria-expanded", String(open));
            const height = content.getBoundingClientRect().height;
            for (const animation of content.getAnimations()) animation.cancel();
            content.classList.toggle("is-expanded", open);

            if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
                content.style.maxHeight = "none";
                const animation = content.animate([{ height: `${height}px` }, { height: `${open ? content.scrollHeight : Math.min(240, content.scrollHeight)}px` }],
                    { duration: 200, easing: "cubic-bezier(0.32, 0.72, 0, 1)" });
                animation.onfinish = () => { content.style.maxHeight = ""; };
            }

            this.transcript.queueToolMeasurement(wrapper);
        });

        return wrapper;
    }

    toolSteps(tasks, steps = [], thinking = [], updates = [], streamTool = null, key = "", rounds = null, previousSteps = null) {
        const list = document.createElement("div");
        const seenThinking = new Set();
        const seenTasks = new Set();
        const calls = new Map();
        const previousTasks = new Map([...(previousSteps?.children || [])].filter((node) => node.dataset.taskId)
            .map((node) => [node.dataset.taskId, node]));
        const previousThinking = new Map([...(previousSteps?.children || [])].filter((node) => node.dataset.thinkingId)
            .map((node) => [node.dataset.thinkingId, node]));
        list.className = "chat-tool-steps";

        for (const step of steps) {
            for (const call of step?.tool_calls || []) calls.set(call.id, call);
        }

        const appendThinking = (text, streaming = false) => {
            const id = `${key}:${seenThinking.size}`;
            text = text?.replace(/<\/?(?:think|tool_response)>/g, "").trim() || "";
            if ((!text && !(streaming && previousThinking.has(id))) || seenThinking.has(text)) return;
            seenThinking.add(text);
            const reasoning = document.createElement("div");
            reasoning.className = "chat-thinking-section";
            reasoning.dataset.thinkingId = id;
            reasoning.thinkingText = text;
            reasoning.streamingThinking = streaming;
            if (previousThinking.get(id)?.thinkingText === text) {
                list.append(reasoning);
                return;
            }

            const content = document.createElement("div");
            const button = document.createElement("button");
            const expanded = this.transcript.expandedThinkingSections.has(id);
            content.id = `chat-thinking-${encodeURIComponent(id)}`;
            content.className = "chat-activity-commentary chat-message-text";
            if (streaming && previousThinking.has(id)) content.streamingSource = text.replaceAll("<", "&lt;");
            else if (streaming) this.transcript.renderStreamingMarkdown(content, text.replaceAll("<", "&lt;"), true);
            else content.innerHTML = this.transcript.renderMarkdown(text.replaceAll("<", "&lt;"));
            content.classList.toggle("is-expanded", expanded);
            button.type = "button";
            button.className = "chat-thinking-expand";
            button.hidden = true;
            button.textContent = expanded ? "Show less" : "Show more";
            button.setAttribute("aria-controls", content.id);
            button.setAttribute("aria-expanded", String(expanded));
            reasoning.append(content, button);
            reasoning.measure = () => content.scrollHeight <= 160 && !this.transcript.expandedThinkingSections.has(id);
            reasoning.applyMeasurement = (hidden) => {
                button.hidden = hidden;
                reasoning.classList.toggle("is-overflowing", !hidden);
            };
            this.transcript.queueToolMeasurement(reasoning);
            reasoning.addEventListener("click", (event) => {
                if (button.hidden) return;
                const target = event.target.closest("a, button, input, select, textarea");
                if (target && target !== button) return;
                const selection = window.getSelection();
                if (selection && !selection.isCollapsed && selection.containsNode(content, true)) return;

                const open = !this.transcript.expandedThinkingSections.has(id);
                if (open) this.transcript.expandedThinkingSections.add(id);
                else this.transcript.expandedThinkingSections.delete(id);
                button.textContent = open ? "Show less" : "Show more";
                button.setAttribute("aria-expanded", String(open));
                const height = content.getBoundingClientRect().height;
                for (const animation of content.getAnimations()) animation.cancel();
                content.classList.toggle("is-expanded", open);

                if (!window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
                    content.style.maxHeight = "none";
                    const animation = content.animate([{ height: `${height}px` }, { height: `${open ? content.scrollHeight : Math.min(160, content.scrollHeight)}px` }],
                        { duration: 200, easing: "cubic-bezier(0.32, 0.72, 0, 1)" });
                    animation.onfinish = () => { content.style.maxHeight = ""; };
                }

                this.transcript.queueToolMeasurement(reasoning);
            });

            for (const link of content.querySelectorAll("a")) {
                link.target = "_blank";
                link.rel = "noopener noreferrer";
            }

            list.append(reasoning);
        };
        const appendTask = (task) => {
            if (!task || seenTasks.has(task.id)) return;
            seenTasks.add(task.id);
            const call = calls.get(task.external_id) || task.call;
            const output = task.output === null || task.output === undefined ? []
                : Array.isArray(task.output) ? task.output : [task.output];
            const hasInput = call?.args && Object.keys(call.args).length > 0;
            const expandable = hasInput || output.length > 0 || task.status === "error" && task.reason;
            const signature = JSON.stringify([task.status, call, output, task.reason, task.started_at, task.ended_at]);
            const previous = previousTasks.get(task.id);

            if (previous?.toolSignature === signature) {
                const placeholder = document.createElement(previous.tagName);
                placeholder.dataset.taskId = task.id;
                placeholder.toolSignature = signature;
                list.append(placeholder);
                return;
            }

            const row = document.createElement(expandable ? "details" : "div");
            const header = document.createElement(expandable ? "summary" : "div");
            const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
            const label = document.createElement("span");
            const name = task.name.slice("tool.".length);
            row.className = "chat-tool-step";
            row.dataset.taskId = task.id;
            row.toolSignature = signature;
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

            if (task.status === "complete" && task.started_at && task.ended_at) {
                const elapsed = Date.parse(task.ended_at) - Date.parse(task.started_at);

                if (Number.isFinite(elapsed) && elapsed >= 0) {
                    const duration = document.createElement("span");
                    duration.className = "chat-tool-duration";
                    duration.textContent = elapsed < 1000 ? `${Math.round(elapsed)}ms` : elapsed < 60000
                        ? `${(elapsed / 1000).toFixed(1)}s` : `${Math.floor(elapsed / 60000)}m ${Math.floor(elapsed % 60000 / 1000)}s`;
                    duration.setAttribute("aria-label", `Completed in ${duration.textContent}`);
                    header.append(duration);
                }
            }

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
                row.open = this.transcript.expandedTools.has(task.id);
                const content = document.createElement("div");
                content.className = "chat-tool-step-content";

                if (hasInput) {
                    content.append(this.toolContent(`${task.id}:input`, call.args, true));
                }

                if (output.length || task.status === "error" && task.reason) {
                    const caption = document.createElement("span");
                    caption.textContent = task.status === "error" ? "Error:" : "Result:";
                    content.append(caption);
                    if (task.status === "error") {
                        content.append(this.toolContent(`${task.id}:error`, task.reason));
                    } else {
                        output.forEach((part, index) => {
                            content.append(this.toolContent(`${task.id}:result:${index}`, part?.type === "json" ? part.json : part?.text || "", part?.type === "json"));
                        });
                    }
                }

                const panel = document.createElement("div");
                panel.className = "chat-activity-panel";
                panel.append(content);
                row.append(panel);
                header.addEventListener("click", (event) => {
                    event.preventDefault();
                    const open = !this.transcript.expandedTools.has(task.id);
                    if (open) this.transcript.expandedTools.add(task.id);
                    else this.transcript.expandedTools.delete(task.id);
                    this.transcript.animateDisclosure(row, panel, open);
                    if (open) panel.querySelectorAll(".chat-tool-content").forEach((item) => this.transcript.queueToolMeasurement(item));
                });
            }

            list.append(row);
        };

        const appendStreamTool = (streamTool, toolKey) => {
            const previous = previousTasks.get(toolKey);

            if (previous?.toolSignature === streamTool) {
                const placeholder = document.createElement(previous.tagName);
                placeholder.dataset.taskId = toolKey;
                placeholder.toolSignature = streamTool;
                list.append(placeholder);
                return;
            }

            const row = document.createElement("details");
            const summary = document.createElement("summary");
            const panel = document.createElement("div");
            const content = document.createElement("div");
            row.className = "chat-tool-step";
            row.dataset.taskId = toolKey;
            row.toolSignature = streamTool;
            row.open = this.transcript.expandedTools.has(toolKey);
            summary.className = "chat-tool-step-header";
            summary.textContent = "Preparing tool call";
            panel.className = "chat-activity-panel";
            content.className = "chat-tool-step-content";
            let value = streamTool;
            let json = false;

            try {
                value = JSON.parse(streamTool);
                json = value !== null && typeof value === "object";
            } catch {}

            content.append(this.toolContent(`${toolKey}:input`, value, json));
            panel.append(content);
            row.append(summary, panel);
            summary.addEventListener("click", (event) => {
                event.preventDefault();
                const open = !this.transcript.expandedTools.has(toolKey);
                if (open) this.transcript.expandedTools.add(toolKey);
                else this.transcript.expandedTools.delete(toolKey);
                this.transcript.animateDisclosure(row, panel, open);
                if (open) panel.querySelectorAll(".chat-tool-content").forEach((item) => this.transcript.queueToolMeasurement(item));
            });
            list.append(row);
        };

        for (const step of steps) {
            if (step?.role !== "agent") continue;

            for (const part of Array.isArray(step.content) ? step.content : []) {
                if (part?.type === "thinking") appendThinking(part.thinking);
            }

            for (const call of step.tool_calls || []) appendTask(tasks.find((task) => task.external_id === call.id));
        }

        if (rounds) {
            for (const round of rounds) {
                appendThinking(round.thinking, true);

                for (const call of round.calls || []) {
                    calls.set(call.id, call);
                    appendTask(tasks.find((task) => task.external_id === call.id));
                }

                if (round.tool !== null && round.tool !== undefined) appendStreamTool(round.tool, `stream:${key}:${round.number}`);
            }
        } else {
            for (const text of thinking) appendThinking(text);
        }

        for (const update of updates) appendThinking(update.text);
        for (const task of tasks) appendTask(task);
        if (!rounds && streamTool !== null) appendStreamTool(streamTool, `stream:${key}`);

        return list;
    }

    render(transcript, key, activity, tasks = [], steps = [], thinking = [], streamTool = null, rounds = null, previousSteps = null) {
        this.transcript = transcript;
        const updates = activity?.updates || [];
        const entries = this.toolSteps(tasks, steps, thinking, updates, streamTool, key, rounds, previousSteps);
        const hasContent = [...entries.children].some((entry) => !entry.dataset.thinkingId || entry.thinkingText?.trim());
        const active = activity?.active;
        const label = active ? "Working" : activity?.elapsed ? `Worked for ${activity.elapsed}`
            : activity?.incomplete ? "Incomplete" : "Completed";
        const container = this;
        container.className = "chat-run-activity";
        container.classList.toggle("is-active", !!active);

        if (hasContent) {
            const details = document.createElement("details");
            const summary = document.createElement("summary");
            const status = document.createElement("span");
            const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
            const panel = document.createElement("div");
            details.open = this.transcript.expandedThinking.has(key);
            details.dataset.activityId = key;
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
                const open = !this.transcript.expandedThinking.has(key);
                if (open) this.transcript.expandedThinking.add(key);
                else this.transcript.expandedThinking.delete(key);
                this.transcript.animateDisclosure(details, panel, open);
                this.transcript.dispatchEvent(new CustomEvent("nim-activity-toggle", { bubbles: true, detail: { key, open } }));
                if (open) panel.querySelectorAll(".chat-tool-content, .chat-thinking-section").forEach((item) => this.transcript.queueToolMeasurement(item));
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
            const line = document.createElement("span");
            const status = document.createElement("span");
            line.className = "chat-activity-label";
            status.textContent = label;
            line.append(status);
            container.append(line);
        }

        return container;
    }

});
