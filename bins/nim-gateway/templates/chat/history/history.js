customElements.define("nim-chat-history", class extends HTMLElement {
    connectedCallback() {
        this.list = this.querySelector("#chat-history");
        this.rows = new Map();
        this.top = document.createElement("li");
        this.bottom = document.createElement("li");
        this.top.setAttribute("aria-hidden", "true");
        this.bottom.setAttribute("aria-hidden", "true");
        this.chats = [];
        this.listeners = new AbortController();
        this.list.addEventListener("scroll", () => this.schedule(), { signal: this.listeners.signal });
        window.addEventListener("resize", () => this.schedule(), { signal: this.listeners.signal });
    }

    disconnectedCallback() {
        this.listeners?.abort();
        cancelAnimationFrame(this.frame);
        this.rows.clear();
        this.chats = [];
    }

    messageLabel(content, fallback = "") {
        if (content && !Array.isArray(content) && typeof content === "object" && content.role) content = content.content;
        const text = typeof content === "string" ? content : Array.isArray(content)
            ? content.filter((part) => part?.type === "text" || part?.type === "url")
                .map((part) => part.type === "text" ? part.text : part.url).join(" ") : "";
        return (text || fallback || "New chat").replace(/\s+/g, " ").trim();
    }

    update(chats, chatId) {
        this.chats = chats;
        this.chatId = chatId;
        this.render();
    }

    schedule() {
        if (!this.frame) this.frame = requestAnimationFrame(() => this.render());
    }

    render() {
        cancelAnimationFrame(this.frame);
        this.frame = 0;
        const rowHeight = 38;
        const start = Math.max(0, Math.floor(this.list.scrollTop / rowHeight) - 5);
        const end = Math.min(this.chats.length, start + Math.ceil(this.list.clientHeight / rowHeight) + 10);
        this.top.style.height = `${start * rowHeight}px`;
        this.bottom.style.height = `${(this.chats.length - end) * rowHeight}px`;
        const nextRows = new Map();
        const rows = this.chats.slice(start, end).map((chat) => {
            const item = this.rows.get(chat.id) || document.createElement("li");
            const link = item.firstElementChild || document.createElement("a");
            link.href = `/web/chat/${encodeURIComponent(chat.id)}`;
            const label = this.messageLabel(chat.last_message?.content, chat.summary);
            if (link.textContent !== label) link.textContent = label;
            if (chat.id === this.chatId) link.setAttribute("aria-current", "page");
            else link.removeAttribute("aria-current");
            if (!link.parentElement) item.append(link);
            nextRows.set(chat.id, item);
            return item;
        });
        const children = [this.top, ...rows, this.bottom];
        for (let index = 0; index < children.length; index++) {
            if (this.list.children[index] !== children[index]) this.list.insertBefore(children[index], this.list.children[index] || null);
        }
        for (const child of [...this.list.children]) if (!children.includes(child)) child.remove();
        this.rows = nextRows;
    }
});
