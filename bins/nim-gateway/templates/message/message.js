customElements.define("nim-message", class extends HTMLElement {
    connectedCallback() {
        const template = document.getElementById("message-template");
        const { message, annotations } = template.dataset;
        this.message = JSON.parse(message);
        this.annotations = JSON.parse(annotations);
        this.artifacts = this.message.artifacts || [];
        this.tasks = JSON.parse(template.dataset.tasks || "[]");
        this.append(template.content.cloneNode(true));
        this.dialog = this.querySelector("dialog");
        const usage = this.message.content?.usage;
        const count = (value) => Number.isSafeInteger(value) && value >= 0;
        const rate = Number.isFinite(usage?.tokens_per_second) && usage.tokens_per_second >= 0;
        const statistics = [];

        if (count(usage?.input_tokens)) statistics.push(["Input", `${usage.input_tokens.toLocaleString()} in`, '<path d="M12 3v12m-4-4 4 4 4-4M5 17v3h14v-3"></path>']);
        if (count(usage?.output_tokens)) statistics.push(["Output", `${usage.output_tokens.toLocaleString()} out`, '<path d="M12 16V4m-4 4 4-4 4 4M5 17v3h14v-3"></path>']);
        if (count(usage?.total_tokens)) statistics.push(["Total tokens", `${usage.total_tokens.toLocaleString()} tokens`, '<path d="M4 7h16M4 12h16M4 17h16"></path>']);
        if (rate) statistics.push(["Speed", `${usage.tokens_per_second.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })} tok/s`, '<path d="m13 2-9 12h7l-1 8 10-12h-7z"></path>']);
        if (count(usage?.output_tokens) && rate && usage.tokens_per_second > 0) {
            const seconds = usage.output_tokens / usage.tokens_per_second;

            if (Number.isFinite(seconds)) statistics.push(["Estimated generation time", `~${seconds.toLocaleString(undefined, { maximumFractionDigits: 2 })}s`, '<circle cx="12" cy="12" r="9"></circle><path d="M12 7v5l3 2"></path>']);
        }

        if (statistics.length) {
            const list = document.createElement("dl");
            list.className = "message-view-usage";

            for (const [label, value, icon] of statistics) {
                const item = document.createElement("div");
                const key = document.createElement("dt");
                const detail = document.createElement("dd");
                const symbol = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                symbol.setAttribute("viewBox", "0 0 24 24");
                symbol.setAttribute("aria-hidden", "true");
                symbol.innerHTML = icon;
                key.textContent = label;
                detail.textContent = value;
                item.title = label;
                if (label === "Speed") item.className = "message-view-usage-speed";
                item.append(symbol, key, detail);
                list.append(item);
            }

            this.querySelector(".message-view-header").append(list);
            this.dialog.classList.add("has-usage");
        }

        this.querySelector("[data-close]")?.addEventListener("click", () => this.dialog.close());
        const tabs = [...this.querySelectorAll("[data-tab]")];
        tabs.forEach((button) => {
            button.onclick = () => this.render(button.dataset.tab);
            button.onkeydown = (event) => {
                const index = tabs.indexOf(button);
                const next = event.key === "ArrowRight" ? (index + 1) % tabs.length
                    : event.key === "ArrowLeft" ? (index + tabs.length - 1) % tabs.length
                    : event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1 : -1;

                if (next < 0) return;

                event.preventDefault();
                this.render(tabs[next].dataset.tab);
                tabs[next].focus();
            };
        });
    }

    formatDate(value) {
        return new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(new Date(value));
    }

    label(value) {
        return String(value).replaceAll("_", " ").replace(/\b\w/g, (letter) => letter.toUpperCase());
    }

    percent(value) {
        return `${Math.round((value || 0) * 100)}%`;
    }

    confidenceClass(value) {
        const percent = Math.round((value || 0) * 100);
        return percent < 50 ? "is-low" : percent < 80 ? "is-medium" : "is-high";
    }

    messageText(content) {
        if (typeof content === "string") return content;
        if (Array.isArray(content)) return content.map((item) => this.messageText(item)).filter(Boolean).join("");
        switch (content?.type) {
            case "text": return content.text;
            case "url": return content.url;
            case "json": return JSON.stringify(content.json, null, 2);
            default: return "";
        }
    }

    renderMarkdown(content) {
        const renderer = new marked.Renderer();
        renderer.html = () => "";
        return DOMPurify.sanitize(marked.parse(content, { gfm: true, renderer }));
    }

    async copyPayload(button) {
        await navigator.clipboard.writeText(JSON.stringify(this.message, null, 2));
        const icon = button.querySelector("svg");
        if (!button || !icon) return;
        clearTimeout(this.copyTimer);
        icon.innerHTML = '<path d="m5 13 4 4L19 7"></path>';
        button.classList.add("is-copied");
        this.copyTimer = setTimeout(() => {
            icon.innerHTML = '<rect x="8.5" y="8.5" width="11" height="11" rx="2"></rect><path d="M16.5 8.5v-2a2 2 0 0 0-2-2h-8a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"></path>';
            button.classList.remove("is-copied");
        }, 2000);
    }

    render(tab) {
        const body = this.querySelector(".message-view-body");
        body.classList.toggle("is-content", tab === "content");
        body.classList.toggle("is-json", tab === "json");
        this.querySelectorAll("[data-tab]").forEach((button) => {
            button.ariaSelected = String(button.dataset.tab === tab);
            button.tabIndex = button.dataset.tab === tab ? 0 : -1;
        });
        body.replaceChildren(tab === "content" ? this.contentView() : tab === "json" ? this.jsonView()
            : tab === "events" ? this.eventsView() : this.detailsView());
    }

    contentView() {
        const section = document.createElement("section");
        section.className = "message-content";
        const thinking = Array.isArray(this.message.content?.content)
            ? this.message.content.content.filter((part) => part?.type === "thinking" && part.thinking)
                .map((part) => part.thinking.replace(/<\/?(?:think|tool_response)>/g, ""))
                .filter((text) => text.trim()).join("\n\n")
            : "";
        const content = document.createElement("div");
        content.className = "message-content-markdown";
        if (thinking) {
            const details = document.createElement("details");
            const summary = document.createElement("summary");
            const reasoning = document.createElement("div");
            details.className = "message-content-thinking";
            summary.textContent = "Thinking";
            reasoning.innerHTML = this.renderMarkdown(thinking.replaceAll("<", "&lt;"));
            if (reasoning.textContent.trim() || reasoning.querySelector("img")) {
                details.append(summary, reasoning);
                content.append(details);
            }
        }
        const answer = document.createElement("div");
        answer.innerHTML = this.renderMarkdown(this.messageText(this.message.content?.content));
        content.append(answer);
        for (const link of content.querySelectorAll("a")) {
            link.target = "_blank";
            link.rel = "noopener noreferrer";
        }
        section.append(content);
        return section;
    }

    detailsView() {
        const fragment = document.createDocumentFragment();
        const summaryHeader = document.createElement("div");
        summaryHeader.className = "message-summary-header";
        const summary = document.createElement("section");
        summary.className = "message-summary";
        const title = document.createElement("h4");
        title.textContent = "Summary";
        summaryHeader.append(title);
        if (this.message.confidence > 0) {
            const confidence = document.createElement("strong");
            confidence.textContent = `${this.percent(this.message.confidence)} confidence`;
            summaryHeader.append(confidence);
        }
        summary.innerHTML = renderSummaryMarkdown(this.message.summary || "No summary available.");
        const metadata = document.createElement("dl");
        metadata.className = "message-metadata";
        for (const [label, value] of [["Confidence", this.message.confidence], ["Salience", this.message.salience], ["Strength", this.message.strength]].filter(([, value]) => Number.isFinite(value))) {
            const row = document.createElement("div");
            const key = document.createElement("dt");
            const detail = document.createElement("dd");
            key.textContent = label;
            detail.textContent = this.percent(value);
            row.append(key, detail);
            metadata.append(row);
        }
        fragment.append(summaryHeader, summary, metadata, this.annotationView(), this.artifactView());
        return fragment;
    }

    sectionHeader(title, count, label) {
        const header = document.createElement("div");
        header.className = "message-section-header";
        const heading = document.createElement("h4");
        const total = document.createElement("span");
        heading.textContent = title;
        total.textContent = `${count} ${label}`;
        header.append(heading, total);
        return header;
    }

    artifactType(artifact) {
        const type = artifact.media_type?.split(";", 1)[0].trim().toLowerCase();
        if (type?.startsWith("image/")) return "image";
        if (type?.startsWith("audio/")) return "audio";
        if (type?.startsWith("video/")) return "video";
        const extension = artifact.name?.split(".").pop()?.toLowerCase();
        if (["avif", "gif", "jpeg", "jpg", "png", "svg", "webp"].includes(extension)) return "image";
        if (["aac", "flac", "m4a", "mp3", "ogg", "wav"].includes(extension)) return "audio";
        if (["mkv", "mov", "mp4", "webm"].includes(extension)) return "video";
        return "document";
    }

    artifactIcon(type) {
        if (type === "image") return '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3.5" y="4" width="17" height="16" rx="2"></rect><path d="m4 16 5-5 3.5 3.5 2.5-2.5 5 5M16.5 8.5h.01"></path></svg>';
        if (type === "audio") return '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 18V6l10-2v12M9 9l10-2M9 18c0 2-5 3-5 0s5-2 5 0M19 16c0 2-5 3-5 0s5-2 5 0"></path></svg>';
        if (type === "video") return '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3.5" y="5" width="17" height="14" rx="2"></rect><path d="m10 9 5 3-5 3z"></path></svg>';
        return '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 2h9l5 5v15H5zM14 2v6h5M8 12h8M8 16h8"></path></svg>';
    }

    async openArtifact(artifact, trigger) {
        await openArtifactView(artifact.id, trigger);
    }

    annotationView() {
        const section = document.createElement("section");
        section.className = "message-section";
        section.append(this.sectionHeader("Annotations", this.annotations.length, this.annotations.length === 1 ? "classification" : "classifications"));
        const table = document.createElement("div");
        table.className = "message-annotation-table";
        if (!this.annotations.length) {
            const empty = document.createElement("p");
            empty.className = "message-empty";
            empty.textContent = "No annotations linked to this message.";
            table.append(empty);
        }
        for (const annotation of this.annotations) {
            const row = document.createElement("div");
            row.className = "message-annotation-row";
            const line = document.createElement("div");
            const label = document.createElement("span");
            const text = document.createElement("span");
            const value = document.createElement("span");
            label.className = "message-annotation-label";
            text.className = "message-annotation-text";
            label.textContent = this.label(annotation.type);
            text.textContent = annotation.label ?? annotation.name ?? annotation.keyword;
            value.textContent = this.percent(annotation.confidence);
            line.append(label, text, value);
            const progress = document.createElement("div");
            const fill = document.createElement("span");
            fill.className = this.confidenceClass(annotation.confidence);
            fill.style.width = this.percent(annotation.confidence);
            progress.append(fill);
            row.append(line, progress);
            table.append(row);
        }
        section.append(table);
        return section;
    }

    artifactView() {
        const section = document.createElement("section");
        section.className = "message-section";
        section.append(this.sectionHeader("Artifacts", this.artifacts.length, "attached"));
        const table = document.createElement("div");
        table.className = "message-artifact-table";
        if (!this.artifacts.length) {
            const empty = document.createElement("p");
            empty.className = "message-empty";
            empty.textContent = "No artifacts linked to this message.";
            table.append(empty);
        }
        for (const artifact of this.artifacts) {
            const row = document.createElement("button");
            row.type = "button";
            row.className = "message-artifact-row";
            row.title = `View ${artifact.name || "artifact"}`;
            const icon = document.createElement("span");
            icon.className = "message-artifact-icon";
            const type = this.artifactType(artifact);
            icon.dataset.kind = type;
            icon.innerHTML = this.artifactIcon(type);
            const content = document.createElement("div");
            const name = document.createElement("strong");
            const detail = document.createElement("span");
            name.textContent = artifact.name;
            detail.textContent = [artifact.media_type, artifact.type === "resource" ? "Resource" : "Artifact"].filter(Boolean).join(" · ");
            content.append(name, detail);
            const open = document.createElement("span");
            open.className = "message-artifact-open";
            open.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M14 5h5v5M19 5l-8 8"></path><path d="M18 13v5a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5"></path></svg>';
            row.append(icon, content, open);
            row.onclick = () => { void this.openArtifact(artifact, row); };
            table.append(row);
        }
        section.append(table);
        return section;
    }

    eventsView() {
        const section = document.createElement("section");
        const list = document.createElement("div");
        section.className = "message-section message-tasks";
        section.append(this.sectionHeader("Tasks", this.tasks.length, this.tasks.length === 1 ? "task" : "tasks"));
        list.className = "message-task-list";

        if (!this.tasks.length) {
            const empty = document.createElement("p");
            empty.className = "message-empty";
            empty.textContent = "No tasks linked to this message.";
            list.append(empty);
        }

        for (const { task, events } of this.tasks) {
            const group = document.createElement("details");
            const groupHeader = document.createElement("summary");
            const taskName = document.createElement("span");
            const count = document.createElement("span");
            const groupChevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
            const eventList = document.createElement("div");
            group.className = "message-task-row";
            taskName.className = "message-task-name";
            taskName.textContent = task.name;
            count.className = "message-task-status";
            count.textContent = `${events.length} ${events.length === 1 ? "event" : "events"}`;
            groupChevron.classList.add("message-task-chevron");
            groupChevron.setAttribute("viewBox", "0 0 24 24");
            groupChevron.setAttribute("aria-hidden", "true");
            groupChevron.innerHTML = '<path d="m9 6 6 6-6 6"></path>';
            groupHeader.append(taskName, count, groupChevron);
            eventList.className = "message-task-events";

            if (!events.length) {
                const empty = document.createElement("p");
                empty.className = "message-empty";
                empty.textContent = "No events for this task.";
                eventList.append(empty);
            }

            for (const event of events) {
                const row = document.createElement("details");
                const header = document.createElement("summary");
                const name = document.createElement("span");
                const timestamp = document.createElement("time");
                const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                const output = document.createElement("div");
                row.className = "message-task-row";
                name.className = "message-task-name";
                name.textContent = event.name;
                timestamp.className = "message-task-status";
                timestamp.textContent = this.formatDate(event.created_at);
                chevron.classList.add("message-task-chevron");
                chevron.setAttribute("viewBox", "0 0 24 24");
                chevron.setAttribute("aria-hidden", "true");
                chevron.innerHTML = '<path d="m9 6 6 6-6 6"></path>';
                header.append(name, timestamp, chevron);
                output.className = "message-task-output";

                if (event.content?.type === "json") {
                    const tree = document.createElement("div");
                    tree.className = "message-json-tree";
                    tree.tabIndex = 0;
                    tree.append(this.treeRoot(event.content.json));
                    output.append(tree);
                } else {
                    const text = document.createElement("pre");
                    text.textContent = event.content?.text || "";
                    output.append(text);
                }

                row.append(header, output);
                eventList.append(row);
            }

            group.append(groupHeader, eventList);
            list.append(group);
        }

        section.append(list);
        return section;
    }

    jsonView() {
        const section = document.createElement("section");
        section.className = "message-json";
        const heading = document.createElement("div");
        const title = document.createElement("h4");
        const controls = document.createElement("div");
        title.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M8 4H6a2 2 0 0 0-2 2v4M8 20H6a2 2 0 0 1-2-2v-4M16 4h2a2 2 0 0 1 2 2v4M16 20h2a2 2 0 0 0 2-2v-4"></path></svg>Message payload';
        for (const [label, open] of [["Expand all", true], ["Collapse all", false]]) {
            const button = document.createElement("button");
            button.type = "button";
            button.textContent = label;
            button.onclick = () => this.querySelectorAll(".message-json-tree details").forEach((detail) => { detail.open = open; });
            controls.append(button);
        }
        const copy = document.createElement("button");
        copy.type = "button";
        copy.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="8.5" y="8.5" width="11" height="11" rx="2"></rect><path d="M16.5 8.5v-2a2 2 0 0 0-2-2h-8a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"></path></svg><span>Copy</span>';
        copy.onclick = () => this.copyPayload(copy);
        controls.append(copy);
        heading.append(title, controls);
        const tree = document.createElement("div");
        tree.className = "message-json-tree";
        tree.tabIndex = 0;
        tree.addEventListener("wheel", (event) => {
            if (event.shiftKey || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
            const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? tree.clientHeight : 1;
            const previous = tree.scrollTop;
            tree.scrollTop = Math.max(0, Math.min(tree.scrollTop + event.deltaY * unit, tree.scrollHeight - tree.clientHeight));
            if (tree.scrollTop !== previous) {
                event.preventDefault();
                event.stopPropagation();
            }
        }, { passive: false });
        tree.append(this.treeRoot(this.message));
        requestAnimationFrame(() => { tree.scrollTop = 0; });
        section.append(heading, tree);
        return section;
    }

    treeRoot(value) {
        if (value === null || typeof value !== "object") return this.treeNode("", value);

        const detail = document.createElement("details");
        detail.open = true;
        const summary = document.createElement("summary");
        summary.textContent = Array.isArray(value) ? `Array(${value.length})` : `{${Object.keys(value).length} properties}`;
        const children = document.createElement("div");
        children.className = "message-json-children";
        for (const [key, childValue] of Object.entries(value)) children.append(this.treeNode(key, childValue));
        detail.append(summary, children);
        return detail;
    }

    treeNode(key, value, open = false) {
        if (value !== null && typeof value === "object") {
            const detail = document.createElement("details");
            detail.open = open;
            const summary = document.createElement("summary");
            const name = document.createElement("span");
            const kind = document.createElement("span");
            name.textContent = `${key}:`;
            kind.textContent = Array.isArray(value) ? `Array(${value.length})` : `{${Object.keys(value).length} properties}`;
            summary.append(name, kind);
            const children = document.createElement("div");
            children.className = "message-json-children";
            for (const [childKey, childValue] of Object.entries(value)) children.append(this.treeNode(childKey, childValue));
            detail.append(summary, children);
            return detail;
        }
        const line = document.createElement("div");
        line.className = "message-json-value";
        const name = document.createElement("span");
        const content = document.createElement("span");
        name.textContent = key ? `${key}:` : "";
        content.textContent = value === null ? "null" : typeof value === "string" ? `"${value}"` : String(value);
        content.dataset.type = value === null ? "null" : typeof value;
        line.append(name, content);
        return line;
    }

    open(trigger) {
        this.trigger = trigger;
        this.querySelector("[data-role]").textContent = this.label(this.message.content?.role);
        this.querySelector("[data-id]").textContent = this.message.id;
        const timestamp = this.querySelector("time");
        timestamp.dateTime = this.message.created_at;
        timestamp.textContent = this.formatDate(this.message.created_at);
        this.render("content");
        this.dialog.showModal();
        this.dialog.addEventListener("close", () => this.trigger?.focus(), { once: true });
    }
});
