customElements.define("nim-dev-tools", class extends HTMLElement {
    renderEventDetails(container, value) {
        const entries = value !== null && typeof value === "object"
            ? Object.entries(value)
            : [["content", value]];
        if (entries.length) {
            this.appendFields(container, entries);
        } else {
            container.textContent = Array.isArray(value) ? "Empty array" : "Empty object";
        }
    }

    appendFields(parent, entries) {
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
                const entries = Object.entries(child);
                display.textContent = Array.isArray(child) ? `Array (${entries.length})` : `Object (${entries.length})`;
                line.append(label, display);
                row.append(line);
                const children = document.createElement("div");
                children.className = "dev-tree-children";
                this.appendFields(children, entries);
                row.append(children);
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

        dialog.addEventListener("dev-tools-open", fit, { signal: this.listeners.signal });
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

        this.querySelector("#dev-tools-events").addEventListener("toggle", (event) => {
            const details = event.target;
            if (!details.open || !details.matches(".dev-event > details")) return;
            const tree = details.querySelector(".dev-event-tree");
            if (!tree || tree.dataset.rendered) return;
            const item = Alpine.$data(details).item;
            if (!item) return;
            this.renderEventDetails(tree, item.content);
            tree.dataset.rendered = "true";
        }, { capture: true, signal: this.listeners.signal });
    }

    disconnectedCallback() {
        this.listeners?.abort();
    }
});
