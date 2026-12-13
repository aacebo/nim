customElements.define("nim-dev-tools", class extends HTMLElement {
    renderEventDetails(container, value, expanded) {
        const entries = value !== null && typeof value === "object"
            ? Object.entries(value)
            : [["content", value]];
        if (entries.length) {
            this.appendFields(container, entries, expanded, []);
        } else {
            container.textContent = Array.isArray(value) ? "Empty array" : "Empty object";
        }
    }

    appendFields(parent, entries, expanded, path) {
        for (const [key, child] of entries) {
            const isContainer = child !== null && typeof child === "object";
            const row = document.createElement(isContainer ? "details" : "div");
            row.className = isContainer ? "dev-tree-branch" : "dev-tree-leaf";
            const line = isContainer ? document.createElement("summary") : row;
            line.className = "dev-tree-line";
            const label = document.createElement("span");
            label.className = "dev-tree-key";
            label.textContent = `${key}:`;
            const display = document.createElement("span");
            display.className = "dev-tree-value";
            if (isContainer) {
                const childPath = [...path, key];
                const id = JSON.stringify(childPath);
                const entries = Object.entries(child);
                display.textContent = Array.isArray(child) ? `Array (${entries.length})` : `Object (${entries.length})`;
                line.append(label, display);
                row.append(line);
                const children = document.createElement("div");
                children.className = "dev-tree-children";
                row.append(children);
                row.open = expanded.has(id);
                if (row.open) this.appendFields(children, entries, expanded, childPath);
                row.addEventListener("toggle", () => {
                    if (row.open) {
                        expanded.add(id);
                        if (!children.hasChildNodes()) this.appendFields(children, entries, expanded, childPath);
                    } else {
                        expanded.delete(id);
                        children.replaceChildren();
                    }
                });
            } else {
                display.textContent = child === null ? "null" : String(child).replaceAll("\n", "\\n").replaceAll("\r", "\\r");
                line.append(label, display);
            }
            parent.append(row);
        }
    }

    connectedCallback() {
        if (!this.hasChildNodes()) {
            this.append(document.getElementById("dev-tools-template").content.cloneNode(true));
        }
        this.listeners = new AbortController();
        const dialog = this.querySelector("#dev-tools");
        const header = this.querySelector(".dev-widget-header");
        const resize = this.querySelector(".dev-widget-resize");
        const maximize = this.querySelector("#dev-tools-maximize");
        const list = this.querySelector("#dev-tools-events");
        const count = this.querySelector(".dev-widget-count");
        const heights = new Map();
        const rows = new Map();
        const expanded = new Map();
        const top = document.createElement("li");
        const bottom = document.createElement("li");
        const empty = document.createElement("li");
        top.setAttribute("aria-hidden", "true");
        bottom.setAttribute("aria-hidden", "true");
        empty.className = "dev-event-empty";
        empty.innerHTML = '<span class="dev-empty-mark" aria-hidden="true">›</span>Waiting for events<span class="dev-empty-cursor" aria-hidden="true">_</span>';
        let frame = 0;
        let previousKeys = [];
        const height = (key) => heights.get(key) ?? 31;
        const render = () => {
            frame = 0;
            const keys = devEvents.map((item) => item.key);
            const listTop = list.getBoundingClientRect().top;
            const first = [...list.querySelectorAll(".dev-event")].find((row) => row.getBoundingClientRect().bottom > listTop);
            const anchor = list.scrollTop > 2 && first ? Number(first.dataset.eventKey) : null;

            if (anchor !== null && previousKeys.length && previousKeys[0] !== keys[0]) {
                const oldIndex = previousKeys.indexOf(anchor);
                const newIndex = keys.indexOf(anchor);
                if (oldIndex >= 0 && newIndex >= 0) {
                    const oldOffset = previousKeys.slice(0, oldIndex).reduce((sum, key) => sum + height(key), 0);
                    const newOffset = keys.slice(0, newIndex).reduce((sum, key) => sum + height(key), 0);
                    list.scrollTop += newOffset - oldOffset;
                }
            }

            previousKeys = keys;
            count.textContent = `${keys.length} captured`;
            let start = 0;
            let offset = 0;
            while (start < keys.length && offset + height(keys[start]) < list.scrollTop) offset += height(keys[start++]);
            start = Math.max(0, start - 5);
            const end = Math.min(keys.length, start + 50);
            const visible = devEvents.slice(start, end);
            const nextRows = new Map();

            for (const item of visible) {
                let row = rows.get(item.key);

                if (!row) {
                    row = document.createElement("li");
                    row.className = "dev-event";
                    row.dataset.eventKey = item.key;
                    const details = document.createElement("details");
                    const summary = document.createElement("summary");
                    const chevron = document.createElement("span");
                    const name = document.createElement("span");
                    const time = document.createElement("time");
                    const content = document.createElement("div");
                    const tree = document.createElement("div");
                    summary.className = "dev-event-row";
                    chevron.className = "dev-event-chevron";
                    chevron.setAttribute("aria-hidden", "true");
                    chevron.textContent = "›";
                    name.className = "dev-event-name";
                    name.textContent = item.label;
                    name.title = item.subject;
                    time.dateTime = item.date;
                    time.textContent = item.time;
                    summary.append(chevron, name, time);
                    content.className = "dev-event-details";
                    tree.className = "dev-event-tree";
                    content.append(tree);
                    details.append(summary, content);
                    row.append(details);
                    if (!expanded.has(item.key)) expanded.set(item.key, { open: false, paths: new Set() });
                    const state = expanded.get(item.key);
                    details.open = state.open;
                    if (details.open) this.renderEventDetails(tree, item.content, state.paths);
                    details.addEventListener("toggle", () => {
                        state.open = details.open;
                        if (details.open && !tree.hasChildNodes()) this.renderEventDetails(tree, item.content, state.paths);
                        else if (!details.open) tree.replaceChildren();
                        schedule();
                    });
                }

                nextRows.set(item.key, row);
            }

            top.style.height = `${keys.slice(0, start).reduce((sum, key) => sum + height(key), 0)}px`;
            bottom.style.height = `${keys.slice(end).reduce((sum, key) => sum + height(key), 0)}px`;
            const children = keys.length ? [top, ...nextRows.values(), bottom] : [empty];
            for (let index = 0; index < children.length; index++) {
                if (list.children[index] !== children[index]) list.insertBefore(children[index], list.children[index] || null);
            }
            for (const child of [...list.children]) if (!children.includes(child)) child.remove();
            rows.clear();
            let resized = false;
            for (const [key, row] of nextRows) {
                rows.set(key, row);
                const measured = row.getBoundingClientRect().height;
                if (measured && heights.get(key) !== measured) {
                    heights.set(key, measured);
                    resized = true;
                }
            }
            for (const key of expanded.keys()) if (!keys.includes(key)) expanded.delete(key);
            for (const key of heights.keys()) if (!keys.includes(key)) heights.delete(key);
            if (resized) schedule();
        };
        const schedule = () => {
            if (dialog.open && !frame) frame = requestAnimationFrame(render);
        };
        let restoredBounds;
        const clamp = (value, min, max) => Math.max(min, Math.min(value, max));
        const fit = () => {
            if (!dialog.open || dialog.classList.contains("is-maximized")) return;
            const rect = dialog.getBoundingClientRect();
            const width = Math.min(rect.width, window.innerWidth - 16);
            const height = Math.min(rect.height, window.innerHeight - 16);
            dialog.style.width = `${width}px`;
            dialog.style.height = `${height}px`;
            dialog.style.left = `${clamp(rect.left, 8, Math.max(8, window.innerWidth - width - 8))}px`;
            dialog.style.top = `${clamp(rect.top, 8, Math.max(8, window.innerHeight - height - 8))}px`;
            dialog.style.right = "auto";
        };

        maximize.addEventListener("click", () => {
            if (dialog.classList.contains("is-maximized")) {
                dialog.classList.remove("is-maximized");
                dialog.style.left = `${restoredBounds.left}px`;
                dialog.style.top = `${restoredBounds.top}px`;
                dialog.style.width = `${restoredBounds.width}px`;
                dialog.style.height = `${restoredBounds.height}px`;
                maximize.setAttribute("aria-label", "Maximize events panel");
                maximize.setAttribute("aria-pressed", "false");
                fit();
            } else {
                const rect = dialog.getBoundingClientRect();
                restoredBounds = { left: rect.left, top: rect.top, width: rect.width, height: rect.height };
                dialog.classList.add("is-maximized");
                maximize.setAttribute("aria-label", "Restore events panel");
                maximize.setAttribute("aria-pressed", "true");
            }
        }, { signal: this.listeners.signal });

        dialog.addEventListener("dev-tools-open", () => { fit(); schedule(); }, { signal: this.listeners.signal });
        dialog.addEventListener("close", () => {
            cancelAnimationFrame(frame);
            frame = 0;
            list.replaceChildren();
            rows.clear();
            expanded.clear();
            heights.clear();
            previousKeys = [];
        }, { signal: this.listeners.signal });
        list.addEventListener("scroll", () => {
            header.classList.toggle("is-scrolled", list.scrollTop > 0);
            schedule();
        }, { signal: this.listeners.signal });
        document.addEventListener("nim-dev-events", schedule, { signal: this.listeners.signal });
        this.listeners.signal.addEventListener("abort", () => cancelAnimationFrame(frame), { once: true });
        schedule();
        window.addEventListener("resize", fit, { signal: this.listeners.signal });

        for (const [handle, resizing] of [[header, false], [resize, true]]) {
            handle.addEventListener("pointerdown", (event) => {
                if (event.button !== 0 || dialog.classList.contains("is-maximized") || (!resizing && event.target.closest("button"))) return;
                event.preventDefault();
                fit();
                const rect = dialog.getBoundingClientRect();
                const startX = event.clientX;
                const startY = event.clientY;
                handle.setPointerCapture(event.pointerId);

                const move = (event) => {
                    const dx = event.clientX - startX;
                    const dy = event.clientY - startY;
                    if (resizing) {
                        dialog.style.width = `${clamp(rect.width + dx, Math.min(240, window.innerWidth - rect.left - 8), window.innerWidth - rect.left - 8)}px`;
                        dialog.style.height = `${clamp(rect.height + dy, Math.min(160, window.innerHeight - rect.top - 8), window.innerHeight - rect.top - 8)}px`;
                    } else {
                        dialog.style.left = `${clamp(rect.left + dx, 8, Math.max(8, window.innerWidth - rect.width - 8))}px`;
                        dialog.style.top = `${clamp(rect.top + dy, 8, Math.max(8, window.innerHeight - rect.height - 8))}px`;
                    }
                };
                const end = () => {
                    handle.removeEventListener("pointermove", move);
                    handle.removeEventListener("pointerup", end);
                    handle.removeEventListener("pointercancel", end);
                };

                handle.addEventListener("pointermove", move);
                handle.addEventListener("pointerup", end);
                handle.addEventListener("pointercancel", end);
            }, { signal: this.listeners.signal });
        }

        resize.addEventListener("keydown", (event) => {
            const delta = { ArrowLeft: [-20, 0], ArrowRight: [20, 0], ArrowUp: [0, -20], ArrowDown: [0, 20] }[event.key];
            if (!delta || dialog.classList.contains("is-maximized")) return;
            event.preventDefault();
            const rect = dialog.getBoundingClientRect();
            dialog.style.width = `${clamp(rect.width + delta[0], Math.min(240, window.innerWidth - rect.left - 8), window.innerWidth - rect.left - 8)}px`;
            dialog.style.height = `${clamp(rect.height + delta[1], Math.min(160, window.innerHeight - rect.top - 8), window.innerHeight - rect.top - 8)}px`;
        }, { signal: this.listeners.signal });

    }

    disconnectedCallback() {
        this.listeners?.abort();
    }
});
