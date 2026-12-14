let mermaidModule;
let mermaidId = 0;

customElements.define("nim-mermaid", class extends HTMLElement {
    connectedCallback() {
        if (!this.initialized) {
            this.initialized = true;
            this.source = decodeURIComponent(this.dataset.source);
            this.view = "preview";
            this.generation = 0;
            const code = this.querySelector("pre") || document.createElement("pre");
            const toolbar = document.createElement("div");
            const label = document.createElement("span");
            const tabs = document.createElement("div");
            const copy = document.createElement("button");
            this.codeButton = document.createElement("button");
            this.previewButton = document.createElement("button");
            this.preview = document.createElement("div");
            this.code = code;
            toolbar.className = "nim-mermaid-toolbar";
            label.className = "nim-mermaid-label";
            label.textContent = "Mermaid";
            tabs.className = "nim-mermaid-tabs";
            tabs.setAttribute("role", "tablist");
            tabs.setAttribute("aria-label", "Mermaid view");
            this.codeButton.type = this.previewButton.type = copy.type = "button";
            this.codeButton.textContent = "Code";
            this.previewButton.textContent = "Preview";
            copy.textContent = "Copy";
            copy.setAttribute("aria-label", "Copy Mermaid code");
            for (const button of [this.codeButton, this.previewButton]) button.setAttribute("role", "tab");
            this.codeButton.addEventListener("click", () => this.select("code"));
            this.previewButton.addEventListener("click", () => this.select("preview"));
            tabs.addEventListener("keydown", (event) => {
                if (!["ArrowLeft", "ArrowRight"].includes(event.key) || this.previewButton.disabled) return;
                event.preventDefault();
                const next = document.activeElement === this.codeButton ? "preview" : "code";
                this.select(next);
                (next === "code" ? this.codeButton : this.previewButton).focus();
            });
            copy.addEventListener("click", () => {
                void navigator.clipboard?.writeText(this.source).then(() => {
                    copy.textContent = "Copied";
                    clearTimeout(this.copyTimer);
                    this.copyTimer = setTimeout(() => { copy.textContent = "Copy"; }, 1500);
                }).catch(() => {});
            });
            this.preview.className = "nim-mermaid-preview";
            const id = ++mermaidId;
            this.code.id = `nim-mermaid-code-${id}`;
            this.preview.id = `nim-mermaid-preview-${id}`;
            this.codeButton.id = `nim-mermaid-code-tab-${id}`;
            this.previewButton.id = `nim-mermaid-preview-tab-${id}`;
            this.code.setAttribute("role", "tabpanel");
            this.preview.setAttribute("role", "tabpanel");
            this.code.setAttribute("aria-labelledby", this.codeButton.id);
            this.preview.setAttribute("aria-labelledby", this.previewButton.id);
            this.codeButton.setAttribute("aria-controls", this.code.id);
            this.previewButton.setAttribute("aria-controls", this.preview.id);
            this.preview.hidden = true;
            this.previewButton.disabled = true;
            tabs.append(this.codeButton, this.previewButton);
            toolbar.append(label, tabs, copy);
            this.replaceChildren(toolbar, code, this.preview);
            this.select("preview");
        }

        if (!this.ready && !this.pending && !this.failed) void this.renderDiagram();
    }

    disconnectedCallback() {
        this.generation++;
        this.pending = false;
        clearTimeout(this.copyTimer);
    }

    select(view) {
        this.view = view;
        const preview = view === "preview" && this.ready;
        this.code.hidden = preview;
        this.preview.hidden = !preview;
        this.codeButton.setAttribute("aria-selected", String(!preview));
        this.previewButton.setAttribute("aria-selected", String(preview));
        this.codeButton.tabIndex = preview ? -1 : 0;
        this.previewButton.tabIndex = preview ? 0 : -1;
    }

    async renderDiagram() {
        const generation = ++this.generation;
        this.pending = true;
        try {
            if (!mermaidModule) {
                mermaidModule = import("https://cdn.jsdelivr.net/npm/mermaid@12.4.1/dist/mermaid.esm.min.mjs").then(({ default: mermaid }) => {
                    mermaid.initialize({
                        startOnLoad: false,
                        securityLevel: "strict",
                        suppressErrorRendering: true,
                        htmlLabels: false,
                        secure: ["secure", "securityLevel", "startOnLoad", "maxTextSize", "maxEdges", "suppressErrorRendering", "htmlLabels", "themeCSS"],
                        theme: "dark",
                    });
                    return mermaid;
                }).catch((error) => { mermaidModule = null; throw error; });
            }

            const mermaid = await mermaidModule;
            if (!this.isConnected || generation !== this.generation) return;
            const result = await mermaid.render(`nim-mermaid-${++mermaidId}`, this.source);
            if (!this.isConnected || generation !== this.generation) return;
            const svg = DOMPurify.sanitize(result.svg, { USE_PROFILES: { svg: true, svgFilters: true }, FORBID_TAGS: ["foreignObject", "image", "feImage"] });
            if (!svg || !svg.includes("<svg")) throw new Error("Unable to render Mermaid diagram");
            const document = new DOMParser().parseFromString(svg, "image/svg+xml");
            if (document.querySelector("parsererror")) throw new Error("Unable to render Mermaid diagram");
            for (const node of document.querySelectorAll("*")) {
                const values = [...node.attributes].map((attribute) => attribute.value);
                if (node.localName === "style") values.push(node.textContent);
                for (const value of values) {
                    if (/@import|javascript\s*:|expression\s*\(/i.test(value)) throw new Error("Unsafe Mermaid diagram");
                    for (const match of value.matchAll(/url\(\s*['"]?([^'"\s)]+)['"]?\s*\)/gi)) {
                        if (!match[1].startsWith("#")) throw new Error("Unsafe Mermaid diagram");
                    }
                }
                for (const attribute of node.attributes) {
                    if (["href", "xlink:href", "src"].includes(attribute.name) && !attribute.value.startsWith("#")) {
                        throw new Error("Unsafe Mermaid diagram");
                    }
                }
            }
            this.preview.innerHTML = svg;
            const diagram = this.preview.querySelector("svg");
            const width = diagram?.viewBox?.baseVal?.width;
            if (Number.isFinite(width) && width > 0) {
                diagram.style.width = `${width}px`;
                diagram.style.maxWidth = "none";
            }
            this.ready = true;
            this.previewButton.disabled = false;
            this.select(this.view);
        } catch {
            if (this.isConnected && generation === this.generation) {
                this.failed = true;
                this.select("code");
            }
        } finally {
            if (generation === this.generation) this.pending = false;
        }
    }
});

