customElements.define("nim-chat-composer", class extends HTMLElement {
    configure({ signal, submit, paste, resizeLayout, onEditor, onError }) {
        this.listeners = new AbortController();
        const local = this.listeners.signal;
        signal.addEventListener("abort", () => this.listeners.abort(), { once: true, signal: local });
        this.input = this.querySelector("#chat-input");
        const richInput = this.querySelector("#chat-rich-input");
        const toggle = this.querySelector("#chat-format-toggle");
        const location = this.querySelector("#chat-location");
        let editor;

        this.input.addEventListener("input", () => this.resize(), { signal: local });
        this.input.addEventListener("paste", paste, { signal: local });
        this.input.addEventListener("keydown", (event) => {
            if (editor && (event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === "f") {
                event.preventDefault();
                toggle.click();
                return;
            }

            if (event.isComposing || event.key !== "Enter" || event.shiftKey) return;
            event.preventDefault();
            void submit();
        }, { signal: local });

        if (richInput && toggle) void window.createChatComposer({ element: richInput, input: this.input,
            toggle, signal: local, submit, paste, resize: () => this.resize() }).then((result) => {
            if (!result || local.aborted) return;
            const focused = document.activeElement === this.input;
            editor = result;
            onEditor(editor);
            editor.setEditable(!this.input.readOnly, false);
            this.input.hidden = true;
            richInput.hidden = false;
            toggle.hidden = false;
            if (focused) editor.commands.focus("end");
            resizeLayout();
        }).catch(() => { richInput.replaceChildren(); });

        const updateLocation = () => {
            const active = window.nimContext.active;
            const enabled = window.nimContext.enabled;
            location.setAttribute("aria-pressed", String(active));
            location.setAttribute("aria-label", enabled ? "Disable location" : "Enable location");
            location.title = enabled ? active ? "Disable location" : "Waiting for location" : "Enable location";
            location.classList.toggle("is-active", active);
            const error = window.nimContext.takeError();
            if (error) onError(error);
        };
        location.addEventListener("click", () => window.nimContext.toggle(), { signal: local });
        window.nimContext.events.addEventListener("change", updateLocation, { signal: local });
        updateLocation();
    }

    disconnectedCallback() {
        this.listeners?.abort();
    }

    resize() {
        if (this.input.hidden) return;
        this.input.style.height = "auto";
        this.input.style.height = `${Math.min(this.input.scrollHeight, 144)}px`;
        this.input.style.overflowY = this.input.scrollHeight > 144 ? "auto" : "hidden";
    }
});
