customElements.define("nim-chat-transcript", class extends HTMLElement {
    constructor() {
        super();
        this.scrollPosition = 0;
        this.scrollToBottom = false;
        this.pinnedToBottom = true;
        this.scrollFrame = 0;
        this.scrollAnchor = null;
        this.pendingMeasurements = new Set();
        this.transcriptWidth = null;
        this.programmaticScroll = null;
        this.restoringScroll = false;
        this.userScrolled = false;
        this.userScrolledUp = false;
        this.disclosures = new Set();
        this.pendingRender = null;
        this.rows = new Map();
        this.expandedThinking = new Set();
        this.expandedThinkingSections = new Set();
        this.expandedTools = new Set();
        this.expandedToolContent = new Set();
        this.expandedToolJson = new Map();
        this.expandedStatistics = new Set();
        this.expandedSummaries = new Set();
        this.renderedMessages = new WeakMap();
        this.widgets = new Map();
        this.emotionPopover = null;

        this.addEventListener("scroll", (event) => {
            const scroll = event.target;
            if (!scroll.classList.contains("chat-scroll") || this.querySelector("#chat-transcript").hidden) return;

            const position = scroll.scrollTop;
            const programmatic = this.programmaticScroll !== null && Math.abs(position - this.programmaticScroll) < 1;
            this.programmaticScroll = null;

            if (!programmatic) {
                this.userScrolled = true;
                this.userScrolledUp ||= position < this.scrollPosition;
            }

            this.scrollPosition = position;

            if (!programmatic && !this.disclosures.size) {
                this.scrollAnchor = null;
            }
            this.scheduleScroll();
            if (scroll.scrollTop < 16) this.dispatchEvent(new CustomEvent("nim-chat-history", { bubbles: true }));
            if (scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop < 16) {
                this.dispatchEvent(new CustomEvent("nim-chat-newer", { bubbles: true }));
            }
        }, true);
        this.responseObserver = new IntersectionObserver((entries) => {
            for (const entry of entries) {
                if (entry.isIntersecting && entry.target.dataset.responseId) {
                    this.dispatchEvent(new CustomEvent("nim-response-visible", { bubbles: true, detail: { id: entry.target.dataset.responseId } }));
                }
            }
        });
        this.resizeObserver = new ResizeObserver((entries) => {
            const transcript = this.querySelector("#chat-transcript");
            const entry = entries.find((item) => item.target === transcript);
            if (entry && entry.contentRect.width !== this.transcriptWidth) {
                this.transcriptWidth = entry.contentRect.width;
                this.querySelectorAll(".chat-tool-content, .chat-thinking-section").forEach((item) => this.pendingMeasurements.add(item));
            }

            this.scheduleScroll();
        });
    }

    connectedCallback() {
        const chatTranscript = this.querySelector("#chat-transcript");
        const chatMessageList = this.querySelector("#chat-messages");
        let scrollAnchor = this.querySelector("#chat-scroll-anchor");

        if (chatTranscript && !scrollAnchor) {
            scrollAnchor = document.createElement("button");
            scrollAnchor.id = "chat-scroll-anchor";
            scrollAnchor.type = "button";
            scrollAnchor.hidden = true;
            scrollAnchor.setAttribute("aria-label", "Jump to latest message");
            scrollAnchor.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v14m-6-6 6 6 6-6"></path></svg><span>Jump to latest</span>';
            chatTranscript.append(scrollAnchor);
        }

        if (scrollAnchor) {
            scrollAnchor.onclick = () => {
                this.pinnedToBottom = true;
                this.scrollToBottom = true;
                this.scheduleScroll();
            };
        }

        if (chatTranscript) this.resizeObserver.observe(chatTranscript);
        if (chatMessageList) this.resizeObserver.observe(chatMessageList);
    }

    disconnectedCallback() {
        this.resizeObserver.disconnect();
        this.responseObserver.disconnect();
        cancelAnimationFrame(this.scrollFrame);
        this.scrollFrame = 0;
        this.pendingMeasurements.clear();
        this.rows.clear();
        this.widgets.clear();
        this.pendingRender = null;
        this.expandedThinking.clear();
        this.expandedThinkingSections.clear();
        this.expandedTools.clear();
        this.expandedToolContent.clear();
        this.expandedToolJson.clear();
        this.expandedStatistics.clear();
        this.expandedSummaries.clear();
        this.closeEmotionPopover();
    }

    forgetMessage(id, tasks = []) {
        const keys = [id, ...tasks];
        for (const collection of [this.expandedThinking, this.expandedThinkingSections, this.expandedTools,
            this.expandedToolContent, this.expandedToolJson, this.expandedStatistics, this.expandedSummaries, this.widgets]) {
            for (const key of collection.keys()) {
                if (keys.some((value) => key === value || key.startsWith(`${value}:`) || key.includes(`:${value}:`))) {
                    collection.delete(key);
                }
            }
        }
    }

    closeEmotionPopover() {
        const popover = this.emotionPopover;
        if (!popover) return;

        popover.listeners.abort();
        popover.panel.remove();
        clearTimeout(popover.hideTimer);
        popover.trigger.removeAttribute("aria-describedby");
        this.emotionPopover = null;
    }

    openEmotionPopover(trigger, emotions) {
        if (this.emotionPopover?.trigger === trigger) return;

        this.closeEmotionPopover();
        const panel = document.createElement("div");
        const list = document.createElement("dl");
        const listeners = new AbortController();

        panel.className = "chat-emotion-popover";
        panel.id = `chat-emotion-${trigger.dataset.emotionId}`;
        panel.setAttribute("role", "tooltip");

        for (const emotion of emotions) {
            const item = document.createElement("div");
            const name = document.createElement("dt");
            const confidence = document.createElement("dd");

            name.textContent = emotion.label.charAt(0).toUpperCase() + emotion.label.slice(1);
            confidence.textContent = Number.isFinite(emotion.confidence) ? `${Math.round(emotion.confidence * 100)}%` : "—";
            item.append(name, confidence);
            list.append(item);
        }

        panel.append(list);
        document.body.append(panel);
        trigger.setAttribute("aria-describedby", panel.id);
        const popover = { panel, trigger, listeners, hideTimer: null };
        this.emotionPopover = popover;

        const cancelHide = () => clearTimeout(popover.hideTimer);
        const scheduleHide = () => {
            cancelHide();
            popover.hideTimer = setTimeout(() => {
                if (!trigger.matches(":hover") && !panel.matches(":hover") && !trigger.matches(":focus-visible")) this.closeEmotionPopover();
            }, 150);
        };

        const position = () => {
            if (!trigger.isConnected) {
                this.closeEmotionPopover();
                return;
            }

            const bounds = trigger.getBoundingClientRect();
            const width = panel.offsetWidth;
            const height = panel.offsetHeight;
            const left = Math.max(8, Math.min(bounds.left, window.innerWidth - width - 8));
            const above = bounds.top - height - 8;
            const top = above >= 8 ? above : Math.min(bounds.bottom + 8, window.innerHeight - height - 8);
            panel.classList.toggle("is-below", above < 8);
            panel.style.left = `${left}px`;
            panel.style.top = `${Math.max(8, top)}px`;
        };

        position();
        trigger.addEventListener("pointerenter", cancelHide, { signal: listeners.signal });
        trigger.addEventListener("pointerleave", scheduleHide, { signal: listeners.signal });
        trigger.addEventListener("blur", scheduleHide, { signal: listeners.signal });
        panel.addEventListener("pointerenter", cancelHide, { signal: listeners.signal });
        panel.addEventListener("pointerleave", scheduleHide, { signal: listeners.signal });
        document.addEventListener("keydown", (event) => {
            if (event.key === "Escape") {
                event.preventDefault();
                this.closeEmotionPopover();
            }
        }, { signal: listeners.signal });
        document.addEventListener("scroll", position, { capture: true, signal: listeners.signal });
        window.addEventListener("resize", position, { signal: listeners.signal });
    }

    scheduleScroll(anchor = null) {
        if (anchor && !this.scrollAnchor) this.scrollAnchor = anchor;
        if (this.scrollFrame) return;
        this.scrollFrame = requestAnimationFrame(() => {
            this.scrollFrame = 0;
            const scroll = this.querySelector(".chat-scroll");
            const transcript = this.querySelector("#chat-transcript");
            if (!scroll || !transcript || transcript.hidden || this.disclosures.size) {
                this.restoringScroll = false;
                return;
            }

            const anchor = this.scrollAnchor;
            this.scrollAnchor = null;
            const measurements = [...this.pendingMeasurements].filter((item) => item.isConnected).map((item) => [item, item.measure()]);
            this.pendingMeasurements.clear();
            const maxScroll = Math.max(0, scroll.scrollHeight - scroll.clientHeight);
            const currentScroll = scroll.scrollTop;
            if (this.userScrolled) {
                this.pinnedToBottom = !this.userScrolledUp && maxScroll - currentScroll <= 32;
                this.userScrolled = false;
                this.userScrolledUp = false;
            }

            let position = null;
            if (this.scrollToBottom || this.pinnedToBottom) {
                this.scrollToBottom = false;
                this.pinnedToBottom = true;
                position = maxScroll;
            } else if (anchor && this.rows.has(anchor.key)) {
                const row = this.rows.get(anchor.key).row;
                const offset = row.getBoundingClientRect().top - anchor.top;
                if (offset) position = Math.max(0, Math.min(maxScroll, currentScroll + offset));
            }

            for (const [item, hidden] of measurements) item.applyMeasurement(hidden);
            if (position !== null && Math.abs(position - currentScroll) >= 1) {
                this.programmaticScroll = position;
                scroll.scrollTop = position;
            }
            this.scrollPosition = position ?? currentScroll;
            this.syncScrollFades(scroll, maxScroll - this.scrollPosition, this.scrollPosition);
            this.restoringScroll = false;
        });
    }

    syncScrollFades(scroll, remaining = scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop, position = scroll.scrollTop) {
        scroll.classList.toggle("has-earlier-messages", position > 0);
        scroll.classList.toggle("has-later-messages", remaining > 2);
        const anchor = this.querySelector("#chat-scroll-anchor");

        if (anchor) anchor.hidden = this.pinnedToBottom || remaining <= 32;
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
        return window.nimRenderMarkdown(content);
    }

    renderStreamingMarkdown(element, source, thinking = false) {
        const state = element.streamingMarkdown || { source: "", prefix: "", boundary: document.createComment("") };
        if (state.source === source && element.streamingMarkdown) return;

        const appended = source.length > state.source.length && source.startsWith(state.source);
        const textNodes = () => {
            const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT, {
                acceptNode: (node) => !node.data.trim() && (node.parentNode === element
                    || ["UL", "OL", "TABLE", "THEAD", "TBODY", "TR", "BLOCKQUOTE"].includes(node.parentElement?.tagName))
                    ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
            });
            const nodes = [];
            let node;
            while ((node = walker.nextNode())) nodes.push(node);
            return nodes;
        };
        const oldVisibleText = Array.from(textNodes().map((node) => node.data).join(""));
        const oldText = Array.from(element.textContent);
        const selection = window.getSelection();
        let selected = null;
        if (selection?.rangeCount && element.contains(selection.anchorNode) && element.contains(selection.focusNode)) {
            const offset = (node, position) => {
                const range = document.createRange();
                range.selectNodeContents(element);
                range.setEnd(node, position);
                return range.toString().length;
            };
            selected = [offset(selection.anchorNode, selection.anchorOffset), offset(selection.focusNode, selection.focusOffset)];
        }

        let prefix = "";
        if (!source.includes("[")) {
            let boundary = source.indexOf("\n\n");
            while (boundary >= 0) {
                let end = boundary + 2;
                while (source[end] === "\n") end++;
                const paragraph = source.slice(prefix.length, end);
                if (!paragraph.trim() || /[`*_~<>\\!|]/.test(paragraph)
                    || paragraph.split("\n").some((line) => /^(?: {4}|\t|\s*(?:#{1,6}\s|[-+>]\s|\d+[.)]\s))/.test(line))) break;
                prefix = source.slice(0, end);
                boundary = source.indexOf("\n\n", end);
            }
        }

        if (!element.streamingMarkdown || !prefix.startsWith(state.prefix) || !source.startsWith(state.prefix)) {
            element.replaceChildren(state.boundary);
            state.prefix = "";
        }

        if (prefix.length > state.prefix.length) {
            const template = document.createElement("template");
            template.innerHTML = this.renderMarkdown(prefix.slice(state.prefix.length));
            element.insertBefore(template.content, state.boundary);
            state.prefix = prefix;
        }

        const template = document.createElement("template");
        template.innerHTML = this.renderMarkdown(source.slice(state.prefix.length));
        for (const link of template.content.querySelectorAll("a")) {
            link.target = "_blank";
            link.rel = "noopener noreferrer";
        }
        const previous = [];
        for (let child = state.boundary.nextSibling; child; child = child.nextSibling) previous.push(child);
        const preserveAppend = (old, child, changes) => {
            if (old.isEqualNode(child)) return true;
            if (old.nodeType === Node.TEXT_NODE && child.nodeType === Node.TEXT_NODE && child.data.startsWith(old.data)) {
                changes.push(() => old.appendData(child.data.slice(old.data.length)));
                return true;
            }
            if (old.nodeType !== Node.ELEMENT_NODE || child.nodeType !== Node.ELEMENT_NODE
                || !old.cloneNode(false).isEqualNode(child.cloneNode(false))) return false;

            if (child.childNodes.length === 1 && child.firstChild.nodeType === Node.TEXT_NODE
                && [...old.childNodes].every((node) => node.nodeType === Node.TEXT_NODE
                    || node.nodeType === Node.ELEMENT_NODE && node.classList.contains("chat-stream-change") && node.children.length === 0)
                && child.textContent.startsWith(old.textContent)) {
                changes.push(() => old.append(document.createTextNode(child.textContent.slice(old.textContent.length))));
                return true;
            }

            const oldChildren = [...old.childNodes];
            const newChildren = [...child.childNodes];
            if (oldChildren.length > newChildren.length) return false;
            for (let index = 0; index < oldChildren.length; index++) {
                if (!preserveAppend(oldChildren[index], newChildren[index], changes)) return false;
            }
            if (newChildren.length > oldChildren.length) changes.push(() => old.append(...newChildren.slice(oldChildren.length)));
            return true;
        };
        const children = [...template.content.childNodes].map((child, index) => {
            const old = previous[index];
            if (!old) return child;
            if (old.isEqualNode(child)) return old;
            const changes = [];
            if (appended && preserveAppend(old, child, changes)) {
                for (const change of changes) change();
                return old;
            }
            if (old.nodeType !== Node.ELEMENT_NODE || !old.querySelector(".chat-stream-change")) return child;
            const copy = old.cloneNode(true);
            copy.querySelectorAll(".chat-stream-change").forEach((node) => node.replaceWith(...node.childNodes));
            copy.normalize();
            child.normalize();
            return copy.isEqualNode(child) ? old : child;
        });
        let next = state.boundary.nextSibling;
        for (const child of children) {
            if (child !== next) element.insertBefore(child, next);
            next = child.nextSibling;
        }
        for (const child of previous) if (!children.includes(child)) child.remove();

        const newText = Array.from(element.textContent);
        let visibleStart = 0;
        let visibleEnd = 0;
        while (visibleStart < oldText.length && visibleStart < newText.length && oldText[visibleStart] === newText[visibleStart]) visibleStart++;
        while (visibleEnd < oldText.length - visibleStart && visibleEnd < newText.length - visibleStart
            && oldText[oldText.length - visibleEnd - 1] === newText[newText.length - visibleEnd - 1]) visibleEnd++;
        const visibleNodes = textNodes();
        const newVisibleText = Array.from(visibleNodes.map((node) => node.data).join(""));
        if (appended && newVisibleText.length > oldVisibleText.length
            && oldVisibleText.every((character, index) => character === newVisibleText[index])
            && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
            const nodes = [];
            let offset = 0;
            for (const node of visibleNodes) {
                const length = Array.from(node.data).length;
                nodes.push({ node, start: offset, end: offset + length });
                offset += length;
            }

            const from = oldVisibleText.length;
            const to = newVisibleText.length;
            for (const item of nodes.reverse()) {
                const first = Math.max(from, item.start);
                const last = Math.min(to, item.end);
                if (first >= last || !item.node.parentNode) continue;
                const chars = Array.from(item.node.data);
                const endIndex = chars.slice(0, last - item.start).join("").length;
                const startIndex = chars.slice(0, first - item.start).join("").length;
                item.node.splitText(endIndex);
                const changed = item.node.splitText(startIndex);
                const span = document.createElement("span");
                span.className = `chat-stream-change chat-stream-${thinking ? "thinking" : "add"}`;
                changed.replaceWith(span);
                span.append(changed);
                span.addEventListener("animationend", () => span.replaceWith(...span.childNodes), { once: true });
            }
        }

        for (const link of element.querySelectorAll("a")) {
            link.target = "_blank";
            link.rel = "noopener noreferrer";
        }

        if (selected) {
            const begin = oldText.slice(0, visibleStart).join("").length;
            const oldEnd = oldText.slice(0, oldText.length - visibleEnd).join("").length;
            const newEnd = newText.slice(0, newText.length - visibleEnd).join("").length;
            const low = Math.min(...selected);
            const high = Math.max(...selected);
            if (high <= begin || low >= oldEnd) {
                const positions = selected.map((value) => value >= oldEnd ? value + newEnd - oldEnd : value);
                const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
                const points = [];
                let node;
                let offset = 0;
                while ((node = walker.nextNode())) {
                    for (let index = 0; index < positions.length; index++) {
                        if (!points[index] && positions[index] <= offset + node.length) points[index] = [node, positions[index] - offset];
                    }
                    offset += node.length;
                }
                if (points[0] && points[1]) selection.setBaseAndExtent(...points[0], ...points[1]);
            }
        }

        state.source = source;
        element.streamingMarkdown = state;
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
        const scroll = this.querySelector(".chat-scroll");
        const height = details.open ? panel.getBoundingClientRect().height : 0;
        for (const animation of panel.getAnimations()) animation.cancel();
        this.disclosures.delete(panel);
        cancelAnimationFrame(this.scrollFrame);
        this.scrollFrame = 0;
        this.scrollAnchor = null;
        this.restoringScroll = false;
        this.pinnedToBottom = false;
        this.scrollToBottom = false;

        const syncScroll = () => {
            if (!scroll) return;

            this.pinnedToBottom = scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop <= 2;
            this.syncScrollFades(scroll);
        };

        if (window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
            details.open = open;
            details.classList.remove("is-collapsing");
            syncScroll();
            this.scheduleScroll();
            return;
        }

        details.open = true;
        details.classList.toggle("is-collapsing", !open);
        this.disclosures.add(panel);
        const animation = panel.animate(
            [{ height: `${height}px` }, { height: open ? `${panel.scrollHeight}px` : "0px" }],
            { duration: 200, easing: "cubic-bezier(0.32, 0.72, 0, 1)" },
        );
        animation.onfinish = () => {
            details.open = open;
            details.classList.remove("is-collapsing");
            this.disclosures.delete(panel);
            syncScroll();

            if (!this.disclosures.size && this.pendingRender) {
                const options = this.pendingRender;
                this.pendingRender = null;
                this.render(options);
            }
            this.scheduleScroll();
        };
    }

    toolContent(key, value, json = false) {
        const wrapper = document.createElement("div");
        const content = document.createElement(json ? "div" : "pre");
        const button = document.createElement("button");
        const label = document.createElement("span");
        const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        const expanded = this.expandedToolContent.has(key);
        wrapper.className = "chat-tool-content";
        content.id = `chat-tool-content-${encodeURIComponent(key)}`;

        if (json) {
            if (!this.expandedToolJson.has(key)) this.expandedToolJson.set(key, new Set(["[]"]));
            content.className = "message-json-tree";
            content.tabIndex = 0;
            content.append(window.nimJsonTree.root(value, this.expandedToolJson.get(key), () => this.queueToolMeasurement(wrapper)));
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

        wrapper.measure = () => content.scrollHeight <= 240 && !this.expandedToolContent.has(key);
        wrapper.applyMeasurement = (hidden) => { button.hidden = hidden; };
        this.queueToolMeasurement(wrapper);
        button.addEventListener("click", () => {
            const open = !this.expandedToolContent.has(key);
            if (open) this.expandedToolContent.add(key);
            else this.expandedToolContent.delete(key);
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

            this.queueToolMeasurement(wrapper);
        });

        return wrapper;
    }

    queueToolMeasurement(item) {
        this.pendingMeasurements.add(item);
        this.scheduleScroll();
    }

    statisticsView(message) {
        const usage = message.content?.usage;
        const count = (value) => Number.isSafeInteger(value) && value >= 0;
        const rate = Number.isFinite(usage?.tokens_per_second) && usage.tokens_per_second >= 0;
        const values = [];

        if (rate) values.push(["Speed", `${usage.tokens_per_second.toLocaleString(undefined, { minimumFractionDigits: 2, maximumFractionDigits: 2 })} tok/s`, '<path d="m13 2-9 12h7l-1 8 10-12h-7z"></path>']);
        if (count(usage?.output_tokens) && rate && usage.tokens_per_second > 0) {
            const seconds = usage.output_tokens / usage.tokens_per_second;
            if (Number.isFinite(seconds)) values.push(["Estimated time", `${seconds.toLocaleString(undefined, { maximumFractionDigits: 2 })}s`, '<circle cx="12" cy="12" r="9"></circle><path d="M12 7v5l3 2"></path>']);
        }
        if (count(usage?.total_tokens)) values.push(["Total", `${usage.total_tokens.toLocaleString()} tokens`, null]);

        if (!values.length) return null;

        const details = document.createElement("details");
        const summary = document.createElement("summary");
        const button = document.createElement("button");
        const panel = document.createElement("div");
        const row = document.createElement("div");
        const list = document.createElement("dl");
        details.className = "chat-message-statistics";
        details.open = this.expandedStatistics.has(message.id);
        button.type = "button";
        button.dataset.statisticsId = message.id;
        button.setAttribute("aria-label", "Message statistics");
        button.setAttribute("aria-expanded", String(details.open));
        button.title = "Message statistics";
        button.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 19v-6M12 19V5M19 19V9"></path></svg>';
        const footerButton = button.cloneNode(true);
        footerButton.dataset.statisticsFooter = "true";
        panel.className = "chat-message-statistics-panel";
        row.className = "chat-message-statistics-row";
        list.className = "chat-message-statistics-list";

        for (const [label, value, icon] of values) {
            const item = document.createElement("div");
            const key = document.createElement("dt");
            const detail = document.createElement("dd");
            if (icon) {
                const symbol = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                symbol.setAttribute("viewBox", "0 0 24 24");
                symbol.setAttribute("aria-hidden", "true");
                symbol.innerHTML = icon;
                item.append(symbol);
            }

            key.textContent = label;
            detail.textContent = value;
            item.append(key, detail);
            list.append(item);
        }

        row.append(list, footerButton);
        panel.append(row);
        const toggle = () => {
            const open = !this.expandedStatistics.has(message.id);
            if (open) this.expandedStatistics.add(message.id);
            else this.expandedStatistics.delete(message.id);
            button.setAttribute("aria-expanded", String(open));
            footerButton.setAttribute("aria-expanded", String(open));
            if (!open && document.activeElement === footerButton) button.focus({ preventScroll: true });
            this.animateDisclosure(details, panel, open);
        };
        button.addEventListener("click", toggle);
        footerButton.addEventListener("click", toggle);
        details.append(summary, panel);
        return { details, button };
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
            const expanded = this.expandedThinkingSections.has(id);
            content.id = `chat-thinking-${encodeURIComponent(id)}`;
            content.className = "chat-activity-commentary chat-message-text";
            if (streaming && previousThinking.has(id)) content.streamingSource = text.replaceAll("<", "&lt;");
            else if (streaming) this.renderStreamingMarkdown(content, text.replaceAll("<", "&lt;"), true);
            else content.innerHTML = this.renderMarkdown(text.replaceAll("<", "&lt;"));
            content.classList.toggle("is-expanded", expanded);
            button.type = "button";
            button.className = "chat-thinking-expand";
            button.hidden = true;
            button.textContent = expanded ? "Show less" : "Show more";
            button.setAttribute("aria-controls", content.id);
            button.setAttribute("aria-expanded", String(expanded));
            reasoning.append(content, button);
            reasoning.measure = () => content.scrollHeight <= 160 && !this.expandedThinkingSections.has(id);
            reasoning.applyMeasurement = (hidden) => {
                button.hidden = hidden;
                reasoning.classList.toggle("is-overflowing", !hidden);
            };
            this.queueToolMeasurement(reasoning);
            reasoning.addEventListener("click", (event) => {
                if (button.hidden) return;
                const target = event.target.closest("a, button, input, select, textarea");
                if (target && target !== button) return;
                const selection = window.getSelection();
                if (selection && !selection.isCollapsed && selection.containsNode(content, true)) return;

                const open = !this.expandedThinkingSections.has(id);
                if (open) this.expandedThinkingSections.add(id);
                else this.expandedThinkingSections.delete(id);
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

                this.queueToolMeasurement(reasoning);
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
                row.open = this.expandedTools.has(task.id);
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
                    const open = !this.expandedTools.has(task.id);
                    if (open) this.expandedTools.add(task.id);
                    else this.expandedTools.delete(task.id);
                    this.animateDisclosure(row, panel, open);
                    if (open) panel.querySelectorAll(".chat-tool-content").forEach((item) => this.queueToolMeasurement(item));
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
            row.open = this.expandedTools.has(toolKey);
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
                const open = !this.expandedTools.has(toolKey);
                if (open) this.expandedTools.add(toolKey);
                else this.expandedTools.delete(toolKey);
                this.animateDisclosure(row, panel, open);
                if (open) panel.querySelectorAll(".chat-tool-content").forEach((item) => this.queueToolMeasurement(item));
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

    updateToolSteps(current, next) {
        const tasks = new Map([...current.children].filter((node) => node.dataset.taskId).map((node) => [node.dataset.taskId, node]));
        const thinking = new Map([...current.children].filter((node) => node.dataset.thinkingId).map((node) => [node.dataset.thinkingId, node]));
        const children = [...next.children].map((node) => {
            const previousThinking = thinking.get(node.dataset.thinkingId);
            if (previousThinking) {
                if (previousThinking.thinkingText !== node.thinkingText) {
                    const content = previousThinking.querySelector(".chat-activity-commentary");
                    const newContent = node.querySelector(".chat-activity-commentary");
                    if (node.streamingThinking) this.renderStreamingMarkdown(content, newContent.streamingSource, true);
                    else content.replaceChildren(...newContent.childNodes);
                    previousThinking.thinkingText = node.thinkingText;
                    this.queueToolMeasurement(previousThinking);
                }

                return previousThinking;
            }
            const previous = tasks.get(node.dataset.taskId);
            if (!previous || previous.tagName !== node.tagName) return node;

            if (previous.toolSignature !== node.toolSignature) {
                const header = previous.firstElementChild;
                const newHeader = node.firstElementChild;
                if (!header.isEqualNode(newHeader)) header.replaceChildren(...newHeader.childNodes);
                const panel = previous.querySelector(":scope > .chat-activity-panel");
                const newPanel = node.querySelector(":scope > .chat-activity-panel");
                if (panel && newPanel) panel.replaceChildren(...newPanel.childNodes);
                previous.toolSignature = node.toolSignature;
            }

            return previous;
        });

        for (let index = 0; index < children.length; index++) {
            const child = children[index];
            const previous = current.children[index];
            if (child === previous) continue;

            if (previous && !previous.dataset.taskId && !child.dataset.taskId) {
                if (previous.isEqualNode(child)) children[index] = previous;
                else previous.replaceWith(child);
            } else {
                current.insertBefore(child, previous || null);
            }
        }

        for (const child of [...current.children]) {
            if (!children.includes(child)) child.remove();
        }
    }

    activityView(key, activity, tasks = [], steps = [], thinking = [], streamTool = null, rounds = null, previousSteps = null) {
        const updates = activity?.updates || [];
        const entries = this.toolSteps(tasks, steps, thinking, updates, streamTool, key, rounds, previousSteps);
        const hasContent = [...entries.children].some((entry) => !entry.dataset.thinkingId || entry.thinkingText?.trim());
        const active = activity?.active;
        const label = active ? "Working" : activity?.elapsed ? `Worked for ${activity.elapsed}`
            : activity?.incomplete ? "Incomplete" : "Completed";
        const container = document.createElement("div");
        container.className = "chat-run-activity";
        container.classList.toggle("is-active", !!active);

        if (hasContent) {
            const details = document.createElement("details");
            const summary = document.createElement("summary");
            const status = document.createElement("span");
            const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
            const panel = document.createElement("div");
            details.open = this.expandedThinking.has(key);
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
                const open = !this.expandedThinking.has(key);
                if (open) this.expandedThinking.add(key);
                else this.expandedThinking.delete(key);
                this.animateDisclosure(details, panel, open);
                this.dispatchEvent(new CustomEvent("nim-activity-toggle", { bubbles: true, detail: { key, open } }));
                if (open) panel.querySelectorAll(".chat-tool-content, .chat-thinking-section").forEach((item) => this.queueToolMeasurement(item));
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

    activityRow(activity) {
        const row = document.createElement("li");
        row.className = "chat-activity";
        row.append(this.activityView(activity?.messageId, activity));

        return row;
    }

    updateActivity(activity) {
        const label = this.querySelector(".chat-run-activity.is-active .chat-activity-label span, .chat-run-activity.is-active > .chat-activity-label");

        if (label && activity?.active && label.textContent !== "Working") label.textContent = "Working";
    }

    updateStreamingBody(message) {
        const row = this.rows.get(`message:${message.id}`)?.row;
        if (!row) return false;

        const text = this.messageText(message.content?.content);
        const element = row.querySelector(".chat-message-bubble > .chat-message-text");
        if (!element) return !text.trim();
        if (!text) return false;

        this.renderStreamingMarkdown(element, text);
        this.scheduleScroll();
        return true;
    }

    updateStreaming(message, tasks, steps, activity) {
        if (this.disclosures.size) return false;
        const cached = this.rows.get(`message:${message.id}`);
        const row = cached?.row;
        const oldActivity = row?.querySelector(".chat-run-activity");
        const oldDetails = oldActivity?.querySelector(":scope > details");
        const oldSteps = oldDetails?.querySelector(":scope > .chat-activity-panel > .chat-tool-steps");

        if (!oldSteps || oldDetails.dataset.activityId !== message.reply_to_id) return false;

        const text = this.messageText(message.content?.content);
        const oldText = row.querySelector(".chat-message-bubble > .chat-message-text");

        if (text.trim() && !oldText) return false;

        const thinking = (message.content?.content || []).filter((part) => part?.type === "thinking").map((part) => part.thinking);
        const nextActivity = this.activityView(message.reply_to_id, activity, tasks, steps, thinking, message.stream_tool,
            message.stream_rounds, oldSteps);
        const nextSteps = nextActivity.querySelector(":scope > details > .chat-activity-panel > .chat-tool-steps");

        if (!nextSteps) return false;

        this.updateToolSteps(oldSteps, nextSteps);
        if (oldText) this.renderStreamingMarkdown(oldText, text);
        const oldLatest = oldActivity.querySelector(":scope > .chat-activity-latest");
        const nextLatest = nextActivity.querySelector(":scope > .chat-activity-latest");
        if (oldLatest && nextLatest) oldLatest.textContent = nextLatest.textContent;
        else if (oldLatest) oldLatest.remove();
        else if (nextLatest) oldActivity.append(nextLatest);

        cached.signature = undefined;
        this.scheduleScroll();
        return true;
    }

    render({ open, chatMessages, messageTasks, activityStates, historyLoading, historyError, activity, sendWidgetMessage, responseFailures, retryResponse }) {
        if (this.disclosures.size) {
            this.pendingRender = { open, chatMessages, messageTasks, activityStates, historyLoading, historyError, activity, sendWidgetMessage, responseFailures, retryResponse };
            return;
        }

        const chatTranscript = this.querySelector("#chat-transcript");
        const chatScroll = this.querySelector(".chat-scroll");
        const chatMessageList = this.querySelector("#chat-messages");
        const chatHistoryStatus = this.querySelector("#chat-history-status");
        const wasHidden = chatTranscript.hidden;
        const focusedSummary = document.activeElement?.dataset.summaryId;

        let visibleRow = null;

        if (!wasHidden && !this.scrollToBottom && !this.pinnedToBottom) {
            const scrollTop = chatScroll.getBoundingClientRect().top;
            let first = 0;
            let last = chatMessageList.children.length;

            while (first < last) {
                const middle = Math.floor((first + last) / 2);
                if (chatMessageList.children[middle].getBoundingClientRect().bottom > scrollTop) last = middle;
                else first = middle + 1;
            }

            visibleRow = chatMessageList.children[first] || null;
        }
        const anchor = visibleRow ? { key: visibleRow.dataset.rowKey, top: visibleRow.getBoundingClientRect().top } : null;

        chatTranscript.hidden = !open || chatMessages.size === 0 && !activity;

        if (chatTranscript.hidden) {
            this.closeEmotionPopover();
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
        const rows = [];
        const nextRows = new Map();
        const appendRow = (key, signature, create) => {
            const previous = this.rows.get(key);
            let row = previous?.signature === signature ? previous.row : create();

            if (previous && row !== previous.row) {
                const oldActivity = previous.row.querySelector(".chat-run-activity");
                const newActivity = row.querySelector(".chat-run-activity");
                const oldDetails = oldActivity?.querySelector(":scope > details");
                const newDetails = newActivity?.querySelector(":scope > details");
                const oldBubble = previous.row.querySelector(".chat-message-body > .chat-message-bubble");
                const newBubble = row.querySelector(".chat-message-body > .chat-message-bubble");
                const oldText = oldBubble?.querySelector(":scope > .chat-message-text");
                const newText = newBubble?.querySelector(":scope > .chat-message-text");
                const reuseBubble = oldText && newText?.streamingSource !== undefined;

                if (reuseBubble) this.renderStreamingMarkdown(oldText, newText.streamingSource);

                if (oldDetails && newDetails && oldDetails.dataset.activityId === newDetails.dataset.activityId) {
                    const oldPanel = oldDetails.querySelector(":scope > .chat-activity-panel");
                    const newPanel = newDetails.querySelector(":scope > .chat-activity-panel");
                    const oldBody = previous.row.querySelector(".chat-message-body");
                    const newBody = row.querySelector(".chat-message-body");
                    oldActivity.className = newActivity.className;
                    const oldLabel = oldDetails.querySelector(":scope > summary > span");
                    const newLabel = newDetails.querySelector(":scope > summary > span");
                    if (oldLabel.textContent !== newLabel.textContent) oldLabel.textContent = newLabel.textContent;
                    const oldSteps = oldPanel.querySelector(":scope > .chat-tool-steps");
                    const newSteps = newPanel.querySelector(":scope > .chat-tool-steps");
                    if (oldSteps && newSteps) this.updateToolSteps(oldSteps, newSteps);
                    else oldPanel.replaceChildren(...newPanel.childNodes);
                    const oldLatest = oldActivity.querySelector(":scope > .chat-activity-latest");
                    const newLatest = newActivity.querySelector(":scope > .chat-activity-latest");
                    if (oldLatest && newLatest) oldLatest.textContent = newLatest.textContent;
                    else if (oldLatest) oldLatest.remove();
                    else if (newLatest) oldActivity.append(newLatest);

                    const children = [...newBody.children].map((child) => child === newActivity ? oldActivity
                        : child === newBubble && reuseBubble ? oldBubble : child);
                    for (let index = 0; index < children.length; index++) {
                        if (oldBody.children[index] !== children[index]) oldBody.insertBefore(children[index], oldBody.children[index] || null);
                    }
                    for (const child of [...oldBody.children]) {
                        if (!children.includes(child)) child.remove();
                    }

                    oldBody.className = newBody.className;
                    row = previous.row;
                } else {
                    if (reuseBubble) newBubble.replaceWith(oldBubble);
                }
            }

            row.dataset.rowKey = key;
            nextRows.set(key, { row, signature });
            rows.push(row);
        };

        const appendResponseFailure = (message) => {
            const responseFailure = responseFailures?.get(message.id);
            if (!responseFailure) return;
            appendRow(`failure:${message.id}`, JSON.stringify(responseFailure), () => {
                const row = document.createElement("li");
                const panel = document.createElement("div");
                row.className = "chat-response-failure";
                panel.className = responseFailure.retrying ? "chat-response-retrying" : "chat-response-error";

                if (responseFailure.retrying) {
                    panel.setAttribute("role", "status");
                    const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                    const label = document.createElement("span");
                    icon.setAttribute("viewBox", "0 0 24 24");
                    icon.setAttribute("aria-hidden", "true");
                    icon.innerHTML = '<path d="M20 7v5h-5 M20 12a8 8 0 1 0-2.3 5.7"></path>';
                    label.textContent = "Retrying";
                    panel.append(icon, label);
                } else {
                    panel.setAttribute("role", "alert");
                    const text = document.createElement("div");
                    const title = document.createElement("strong");
                    const detail = document.createElement("div");
                    const button = document.createElement("button");
                    title.textContent = "Generation stopped";
                    detail.textContent = responseFailure.reason.split("\n")[0].replace(/^×\s*/, "");
                    button.type = "button";
                    button.textContent = "↻  Retry";
                    button.disabled = !responseFailure.responseId;
                    button.addEventListener("click", () => { void retryResponse(responseFailure.responseId); });
                    text.append(title, detail);
                    panel.append(text, button);
                }

                row.append(panel);
                return row;
            });
        };

        const isRetrying = (id) => [...(responseFailures?.values() || [])]
            .some((failure) => failure.requestId === id && failure.retrying);

        for (const message of messages) {
            if (message.content?.role === "agent" && !message.content?.content && responseFailures?.has(message.id)
                && !(activity?.active && activity.messageId === message.reply_to_id)) {
                appendResponseFailure(message);
                continue;
            }
            const key = `message:${message.id}`;
            const run = activity?.messageId === message.reply_to_id ? activity : null;
            const signature = JSON.stringify([message, run, tasksFor(message.id), activityStates?.get(message.reply_to_id || message.id), steps.get(message.reply_to_id),
                chatMessages.get(message.reply_to_id), !!window.nimArtifact]);
            const previous = this.rows.get(key);

            if (previous?.signature === signature) {
                appendRow(key, signature, () => previous.row);

                if (activity?.messageId === message.id
                    && !isRetrying(message.id) && !messages.some((item) => item.content?.role === "agent" && item.reply_to_id === message.id)) {
                    appendRow(`activity:${message.id}`, JSON.stringify(activity), () => this.activityRow(activity));
                }

                appendResponseFailure(message);

                continue;
            }

            const row = document.createElement("li");
            const body = document.createElement("div");
            const bubble = document.createElement("div");
            const metadata = document.createElement("div");
            const timestamp = document.createElement("time");
            const actions = document.createElement("div");
            const messageContent = message.content?.content;
            const content = this.messageText(messageContent);
            const streaming = Array.isArray(message.stream_rounds);
            let rendered = this.renderedMessages.get(message);
            if (!rendered) {
                rendered = { content: content && !streaming ? this.renderMarkdown(content) : "" };
                this.renderedMessages.set(message, rendered);
            }
            const isUser = message.content?.role === "user";
            row.className = isUser ? "chat-message-user" : "chat-message-agent";
            if (!isUser && message.reply_to_id && !streaming) row.dataset.responseId = message.id;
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
            copy.addEventListener("click", () => {
                const text = copy.closest(".chat-message-agent, .chat-message-user")?.querySelector(".chat-message-bubble > .chat-message-text");
                void navigator.clipboard?.writeText(text?.streamingMarkdown?.source ?? content)?.catch(() => {});
            });
            const inspect = document.createElement("button");
            inspect.type = "button";
            inspect.setAttribute("aria-label", "View message details");
            inspect.title = "View message details";
            inspect.innerHTML = '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10.8" cy="10.8" r="5.8"></circle><path d="m15.2 15.2 4.3 4.3"></path></svg>';
            inspect.addEventListener("click", () => this.dispatchEvent(new CustomEvent("nim-message-inspect", { bubbles: true, detail: { id: message.id, trigger: inspect } })));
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
                    if (event.pointerType !== "touch") this.openEmotionPopover(emotion, emotions);
                });
                emotion.addEventListener("focus", () => {
                    if (emotion.matches(":focus-visible")) this.openEmotionPopover(emotion, emotions);
                });
                actions.append(emotion);
            }

            metadata.append(timestamp, actions);
            const parts = Array.isArray(messageContent) ? messageContent : [messageContent];
            const hasWidgets = parts.some((part) => part?.type === "widget");
            let pending = "";
            const appendText = () => {
                if (!pending.trim() && !(streaming && previous?.row.querySelector(".chat-message-bubble > .chat-message-text"))) return;
                const text = document.createElement("div");
                text.className = "chat-message-text";
                if (streaming && !hasWidgets) {
                    text.streamingSource = pending;
                    if (!previous?.row.querySelector(".chat-message-bubble > .chat-message-text")) this.renderStreamingMarkdown(text, pending);
                } else text.innerHTML = hasWidgets ? this.renderMarkdown(pending) : rendered.content;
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
                details.open = this.expandedSummaries.has(message.id);
                panel.className = "chat-message-summary-panel";
                section.className = "chat-message-summary";
                section.id = `chat-message-summary-${message.id}`;
                label.textContent = "Summary";
                text.innerHTML = this.renderMarkdown(message.summary);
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
                    const open = !this.expandedSummaries.has(message.id);
                    if (open) this.expandedSummaries.add(message.id);
                    else this.expandedSummaries.delete(message.id);
                    button.setAttribute("aria-expanded", String(open));
                    button.setAttribute("aria-label", open ? "Hide message summary" : "Show message summary");
                    this.animateDisclosure(details, panel, open);
                });
                bubble.append(details);
                actions.append(button);
            }

            if (message.content?.role === "agent" && (visibleText || hasWidgets)) {
                const statistics = this.statisticsView(message);
                if (statistics) {
                    bubble.append(statistics.details);
                    actions.append(statistics.button);
                }
            }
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

                const loadable = message.content?.role === "agent" && !!message.reply_to_id;
                if (run || taskSteps.length || reasoning.length || hasHistory || loadable || message.stream_tool !== undefined) {
                    const activityId = message.reply_to_id || message.id;
                    const previousDetails = previous?.row.querySelector(".chat-run-activity > details");
                    const previousSteps = previousDetails?.dataset.activityId === activityId
                        ? previousDetails.querySelector(":scope > .chat-activity-panel > .chat-tool-steps") : null;
                    body.append(this.activityView(activityId, status, taskSteps, history, reasoning, message.stream_tool, message.stream_rounds, previousSteps));
                }
            }

            if (bubble.childNodes.length) {
                body.append(bubble);
            }
            if (bubble.childNodes.length || attachments.length) body.append(metadata);
            row.append(body);
            appendRow(key, signature, () => row);

            if (activity?.messageId === message.id
                && !isRetrying(message.id) && !messages.some((item) => item.content?.role === "agent" && item.reply_to_id === message.id)) {
                appendRow(`activity:${message.id}`, JSON.stringify(activity), () => this.activityRow(activity));
            }

            appendResponseFailure(message);
        }

        if (activity && !activity.messageId) appendRow("activity:pending", JSON.stringify(activity), () => this.activityRow(activity));

        const focused = document.activeElement?.closest("summary");
        const focusedTask = focused?.parentElement?.dataset.taskId;
        const focusedActivity = focused?.parentElement?.dataset.activityId;
        const focusedStatistics = document.activeElement?.dataset.statisticsId;
        const focusedStatisticsFooter = document.activeElement?.dataset.statisticsFooter;

        this.restoringScroll = true;
        for (let index = 0; index < rows.length; index++) {
            if (chatMessageList.children[index] !== rows[index]) chatMessageList.insertBefore(rows[index], chatMessageList.children[index] || null);
        }

        for (const row of [...chatMessageList.children]) {
            if (!nextRows.has(row.dataset.rowKey) || nextRows.get(row.dataset.rowKey).row !== row) {
                this.responseObserver.unobserve(row);
                row.remove();
            }
        }

        this.rows = nextRows;
        for (const { row } of nextRows.values()) {
            if (row.dataset.responseId) this.responseObserver.observe(row);
        }

        if (this.emotionPopover && !this.emotionPopover.trigger.isConnected) this.closeEmotionPopover();

        if (focusedTask || focusedActivity) {
            const target = [...chatMessageList.querySelectorAll("details")].find((detail) => focusedTask
                ? detail.dataset.taskId === focusedTask : detail.dataset.activityId === focusedActivity);
            target?.querySelector(":scope > summary")?.focus({ preventScroll: true });
        }

        if (focusedStatistics) {
            const target = [...chatMessageList.querySelectorAll("[data-statistics-id]")]
                .find((button) => button.dataset.statisticsId === focusedStatistics
                    && button.dataset.statisticsFooter === focusedStatisticsFooter);
            target?.focus({ preventScroll: true });
        }

        if (focusedSummary) {
            const target = [...chatMessageList.querySelectorAll("[data-summary-id]")]
                .find((button) => button.dataset.summaryId === focusedSummary);
            target?.focus({ preventScroll: true });
        }

        chatHistoryStatus.textContent = historyLoading ? "Loading history…"
            : historyError ? "Unable to load chat history." : "";
        this.scheduleScroll(anchor);
    }
});
