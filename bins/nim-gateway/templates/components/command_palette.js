customElements.define("nim-command-palette", class extends HTMLElement {
    connectedCallback() {
        this.listeners = new AbortController();
        this.dialog = document.createElement("dialog");
        this.dialog.className = "command-palette";
        this.dialog.setAttribute("aria-label", "Command palette");
        const inputWrapper = document.createElement("div");
        inputWrapper.className = "command-palette-input";
        this.input = document.createElement("input");
        this.input.type = "text";
        this.input.setAttribute("role", "combobox");
        this.input.setAttribute("aria-label", "Search commands");
        this.input.setAttribute("aria-controls", "command-palette-list");
        this.input.setAttribute("aria-expanded", "true");
        this.input.setAttribute("aria-autocomplete", "list");
        this.list = document.createElement("ul");
        this.list.id = "command-palette-list";
        this.list.className = "command-palette-list";
        this.list.setAttribute("role", "listbox");
        this.status = document.createElement("p");
        this.status.className = "command-palette-status";
        this.status.setAttribute("role", "status");
        inputWrapper.append(this.input);
        this.dialog.append(inputWrapper, this.list, this.status);
        this.replaceChildren(this.dialog);
        this.commands = [
            { label: "Search", icon: '<circle cx="10.8" cy="10.8" r="5.8"></circle><path d="m15.2 15.2 4.3 4.3"></path>', run: () => this.searchMode() },
            { label: "New Chat", icon: '<path d="M4 5h16v11H9l-5 4z"></path>', run: () => window.location.assign("/web/chat") },
            { label: "Memory", icon: '<circle cx="12" cy="12" r="3"></circle><circle cx="5" cy="7" r="2"></circle><circle cx="19" cy="7" r="2"></circle><circle cx="12" cy="20" r="2"></circle><path d="m6.7 8.1 2.8 2.2m8-2.2-2.8 2.2M12 15v3"></path>', run: () => window.location.assign("/web/memory") },
            { label: "Events", icon: '<path d="M4 5h16v14H4zM7 9l3 3-3 3m5 0h5"></path>', run: async () => {
                await loadView("dev-tools");
                const dialog = document.querySelector("#dev-tools");
                if (!dialog.open) dialog.show();
                dialog.dispatchEvent(new Event("dev-tools-open"));
                Alpine.$data(document.querySelector("#nim-app")).devToolsOpen = true;
                dialog.focus({ preventScroll: true });
            } },
        ];
        this.input.addEventListener("input", () => this.update(), { signal: this.listeners.signal });
        this.input.addEventListener("keydown", (event) => this.keydown(event), { signal: this.listeners.signal });
        this.dialog.addEventListener("close", () => {
            this.controller?.abort();
            clearTimeout(this.timer);
            this.trigger?.focus({ preventScroll: true });
        }, { signal: this.listeners.signal });
        window.addEventListener("keydown", (event) => {
            if (event.isComposing || !(event.metaKey || event.ctrlKey) || !event.shiftKey || event.key.toLowerCase() !== "p") return;
            event.preventDefault();
            if (this.dialog.open) this.dialog.close();
            else this.open();
        }, { signal: this.listeners.signal });
    }

    disconnectedCallback() {
        this.listeners?.abort();
        this.controller?.abort();
        clearTimeout(this.timer);
    }

    open() {
        this.trigger = document.activeElement;
        this.mode = "commands";
        this.input.value = "";
        this.input.placeholder = "Type a command";
        this.input.setAttribute("aria-label", "Search commands");
        this.dialog.showModal();
        this.update();
        this.input.focus();
    }

    searchMode() {
        this.mode = "search";
        this.input.value = "";
        this.input.placeholder = "Search all records";
        this.input.setAttribute("aria-label", "Search all records");
        this.update();
        this.input.focus();
    }

    update() {
        clearTimeout(this.timer);
        this.controller?.abort();
        const query = this.input.value.trim();

        if (this.mode === "commands") {
            this.show(this.commands.filter((command) => command.label.replaceAll(/\s+/g, "").toLowerCase().includes(query.replace(/^>/, "").replaceAll(/\s+/g, "").toLowerCase())));
        } else if (!query) {
            this.show([], "Enter a search query.");
        } else {
            this.show([], "Searching…");
            const controller = new AbortController();
            this.controller = controller;
            this.timer = setTimeout(async () => {
                try {
                    const response = await window.nimContext.fetch(`/search?${new URLSearchParams({ q: query, limit: "20" })}`, { signal: controller.signal });
                    if (!response.ok) throw new Error("Search failed");
                    const results = await response.json();
                    if (controller.signal.aborted) return;
                    this.show(results.map((result) => this.searchResult(result)).filter(Boolean), "No results found.");
                } catch (error) {
                    if (!controller.signal.aborted) this.show([], "Search failed. Try again.");
                }
            }, 300);
        }
    }

    searchResult(result) {
        const record = result?.data;
        const id = record?.id;
        if (typeof id !== "string") return null;
        const type = id.startsWith("message_") ? "Message" : id.startsWith("chat_") ? "Chat"
            : id.startsWith("mem_") ? "Memory" : id.startsWith("artifact_") ? "Artifact" : null;
        if (!type || type === "Message" && !record.chat_id) return null;
        const content = typeof record.content?.content === "string" ? record.content.content : "";
        const label = (record.name || record.summary || content || type).replace(/\s+/g, " ").trim();
        return { label, detail: type, run: () => {
            if (type === "Chat") window.location.assign(`/web/chat/${encodeURIComponent(id)}`);
            else if (type === "Message" && record.chat_id) window.location.assign(`/web/chat/${encodeURIComponent(record.chat_id)}?message=${encodeURIComponent(id)}`);
            else if (type === "Memory") window.location.assign(`/web/memory?memory=${encodeURIComponent(id)}`);
            else if (type === "Artifact") return openArtifactView(id, this.trigger);
        } };
    }

    show(items, empty = "No commands found.") {
        this.items = items;
        this.selected = 0;
        this.status.textContent = items.length ? "" : empty;
        this.list.replaceChildren(...items.map((item, index) => {
            const row = document.createElement("li");
            const button = document.createElement("button");
            const content = document.createElement("span");
            const label = document.createElement("span");
            row.setAttribute("role", "presentation");
            button.type = "button";
            button.className = "command-palette-option";
            button.id = `command-palette-option-${index}`;
            button.setAttribute("role", "option");
            if (item.icon) {
                const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                icon.setAttribute("viewBox", "0 0 24 24");
                icon.setAttribute("aria-hidden", "true");
                icon.innerHTML = item.icon;
                button.append(icon);
            }

            content.className = "command-palette-option-content";
            label.textContent = item.label;
            content.append(label);
            if (item.detail) {
                const detail = document.createElement("small");
                detail.textContent = item.detail;
                content.append(detail);
            }
            button.append(content);
            button.addEventListener("click", () => { void this.select(index); });
            row.append(button);
            return row;
        }));
        this.highlight();
    }

    highlight() {
        const buttons = this.list.querySelectorAll("[role=option]");
        buttons.forEach((button, index) => button.setAttribute("aria-selected", String(index === this.selected)));
        if (buttons[this.selected]) {
            this.input.setAttribute("aria-activedescendant", buttons[this.selected].id);
            buttons[this.selected].scrollIntoView({ block: "nearest" });
        } else this.input.removeAttribute("aria-activedescendant");
    }

    keydown(event) {
        if (event.isComposing) return;
        if (event.key === "ArrowDown" || event.key === "ArrowUp") {
            event.preventDefault();
            if (!this.items.length) return;
            this.selected = (this.selected + (event.key === "ArrowDown" ? 1 : -1) + this.items.length) % this.items.length;
            this.highlight();
        } else if (event.key === "Enter" && this.items.length) {
            event.preventDefault();
            void this.select(this.selected);
        } else if (event.key === "Backspace" && this.mode === "search" && !this.input.value) {
            this.mode = "commands";
            this.input.placeholder = "Type a command";
            this.input.setAttribute("aria-label", "Search commands");
            this.update();
        }
    }

    async select(index) {
        const item = this.items[index];
        if (!item) return;
        if (this.mode === "commands" && item === this.commands[0]) {
            item.run();
            return;
        }

        this.dialog.close();
        try { await item.run(); }
        catch { this.open(); this.show([], "Unable to open this result."); }
    }
});

