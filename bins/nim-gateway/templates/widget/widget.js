customElements.define("nim-widget", class extends HTMLElement {
    configure(widget, context) {
        this.widget = widget;
        this.context = context;
        this.values = {};
        this.defaults = {};
        this.controls = new Map();
    }

    connectedCallback() {
        if (this.initialized || !this.widget) return;
        this.initialized = true;
        const template = this.closest("nim-chat")?.querySelector("#widget-template");
        if (!template) return;
        this.append(template.content.cloneNode(true));
        this.root = this.querySelector(".nim-widget");
        this.error = this.querySelector(".nim-widget-error");
        this.spacing(this.root, this.widget);
        this.renderElements(this.widget.body, this.querySelector(".nim-widget-body"), null, "widget");
    }

    spacing(node, value) {
        if (["small", "medium", "large"].includes(value.padding)) node.classList.add(`size-${value.padding}`);
        if (["small", "medium", "large"].includes(value.margin)) node.classList.add(`margin-${value.margin}`);
    }

    url(value) {
        const url = new URL(value, location.href);
        if (!["http:", "https:"].includes(url.protocol)) throw new Error("Unsupported URL.");
        return url.href;
    }

    media(source, kind) {
        if (source?.type === "url") return this.url(source.url);
        if (source?.type === "base64" && typeof source.base64 === "string"
            && new RegExp(`^${kind}/[a-z0-9.+-]+$`, "i").test(source.mime_type)
            && /^[a-z0-9+/]*={0,2}$/i.test(source.base64)) {
            return `data:${source.mime_type};base64,${source.base64}`;
        }
        throw new Error("Unsupported media source.");
    }

    renderElements(elements, parent, form, path) {
        if (!Array.isArray(elements)) return;
        elements.forEach((element, index) => {
            try {
                const node = this.renderElement(element, form, `${path}.${index}`);
                if (node) parent.append(node);
            } catch (error) {
                this.showError(error);
            }
        });
    }

    renderElement(element, form, path) {
        if (!element || typeof element !== "object") return null;
        const id = element.id || path;
        let node;

        switch (element.type) {
            case "container":
                node = document.createElement("div");
                node.className = "nim-widget-container";
                this.spacing(node, element);
                this.renderElements(element.body, node, form, path);
                return node;
            case "grid":
                node = document.createElement("div");
                node.className = "nim-widget-grid";
                this.spacing(node, element);
                for (const [index, cell] of [...(element.columns || []), ...(element.rows || [])].entries()) {
                    const child = document.createElement("div");
                    child.className = "nim-widget-cell";
                    this.spacing(child, cell);
                    if (Number.isInteger(cell.colspan) && cell.colspan > 0) child.style.gridColumn = `span ${cell.colspan}`;
                    this.renderElements(cell.body, child, form, `${path}.${index}`);
                    node.append(child);
                }
                return node;
            case "text":
                node = document.createElement("div");
                if (element.style === "markdown") {
                    const renderer = new marked.Renderer();
                    renderer.html = () => "";
                    node.innerHTML = DOMPurify.sanitize(marked.parse(element.text || "", { gfm: true, renderer }));
                    for (const link of node.querySelectorAll("a")) {
                        link.target = "_blank";
                        link.rel = "noopener noreferrer";
                    }
                } else node.textContent = element.text || "";
                return node;
            case "image":
            case "audio":
                node = document.createElement(element.type === "image" ? "img" : "audio");
                node.src = this.media(element.src, element.type);
                if (element.type === "image") node.alt = element.alt || "";
                else {
                    node.controls = true;
                    if (element.alt) node.setAttribute("aria-label", element.alt);
                }
                return node;
            case "link":
                node = document.createElement("a");
                node.href = this.url(element.url);
                node.textContent = element.text || element.url;
                node.target = "_blank";
                node.rel = "noopener noreferrer";
                return node;
            case "button":
                node = document.createElement("button");
                node.type = form && !element.action ? "submit" : "button";
                node.className = element.style === "primary" ? "primary" : "";
                if (["small", "medium", "large"].includes(element.size)) node.classList.add(`button-${element.size}`);
                const iconName = typeof element.icon === "string" ? element.icon : element.icon?.name;
                const symbols = {
                    plus: "+", minus: "−", check: "✓", x: "×", pencil: "✎", trash: "⌫", copy: "⧉",
                    save: "▣", send: "➤", search: "⌕", download: "↓", upload: "↑", refresh_cw: "↻",
                    arrow_left: "←", arrow_right: "→", chevron_up: "⌃", chevron_down: "⌄",
                    external_link: "↗", ellipsis: "…", settings: "⚙", info: "ⓘ", alert_triangle: "⚠",
                };
                const icon = document.createElement("span");
                icon.textContent = symbols[iconName] || "";
                icon.setAttribute("aria-hidden", "true");
                const text = document.createElement("span");
                text.textContent = element.text || "";
                if (element.icon?.position === "after") node.append(text, icon);
                else node.append(icon, text);
                if (!element.text) node.setAttribute("aria-label", iconName?.replaceAll("_", " ") || "Action");
                if (element.action) node.addEventListener("click", () => void this.run(element.action, { node, form, value: element.value }));
                return node;
            case "form":
                node = document.createElement("form");
                node.className = "nim-widget-form";
                node.noValidate = false;
                node.widgetDefinition = element;
                this.renderElements(element.body, node, node, path);
                node.addEventListener("submit", (event) => {
                    event.preventDefault();
                    if (node.reportValidity()) void this.run(element.submit || this.widget.submit, { node, form: node, value: this.formValues(node) });
                });
                return node;
            case "text_input":
            case "number_input":
            case "select":
            case "multi_select":
                return this.control(element, id, form, path);
            default:
                throw new Error(`Unsupported widget element: ${element.type || "unknown"}.`);
        }
    }

    control(element, id, form, path) {
        const label = document.createElement("label");
        const caption = document.createElement("span");
        const select = element.type === "select" || element.type === "multi_select";
        const node = document.createElement(select ? "select" : element.multiline ? "textarea" : "input");
        caption.textContent = element.label || "";
        if (!select && !element.multiline) node.type = element.type === "number_input" ? "number" : "text";
        if (element.type === "number_input") node.step = element.decimal ? "any" : "1";
        if (element.type === "multi_select") node.multiple = true;
        if (element.placeholder && !select) node.placeholder = element.placeholder;
        node.required = Boolean(element.required);
        if (element.min_length != null) node.minLength = element.min_length;
        if (element.max_length != null) node.maxLength = element.max_length;
        if (element.min != null) node.min = element.min;
        if (element.max != null) node.max = element.max;
        if (select) {
            if (element.placeholder && !node.multiple) {
                const placeholder = document.createElement("option");
                placeholder.value = "";
                placeholder.textContent = element.placeholder;
                placeholder.disabled = true;
                node.append(placeholder);
            }
            for (const option of element.options || []) {
                const item = document.createElement("option");
                item.value = option.value;
                item.textContent = option.text;
                node.append(item);
            }
        }

        const initial = element.value ?? (node.multiple ? [] : "");
        if (!Object.hasOwn(this.values, path)) {
            this.values[path] = structuredClone(Object.hasOwn(this.widget.state || {}, id) ? this.widget.state[id] : initial);
        }
        if (!Object.hasOwn(this.defaults, path)) this.defaults[path] = structuredClone(this.values[path]);
        this.controls.set(path, { id, node, form, element });
        this.setControl(node, this.values[path]);
        const update = () => {
            const value = node.multiple ? [...node.selectedOptions].map((option) => option.value)
                : element.type === "number_input" ? Number.isFinite(node.valueAsNumber) ? node.valueAsNumber : null : node.value;
            this.values[path] = value;
            return value;
        };
        node.addEventListener("input", update);
        node.addEventListener("change", () => {
            const value = update();
            void this.changed(element, node, form, value);
        });
        label.append(caption, node);
        return label;
    }

    setControl(node, value) {
        if (node.multiple) {
            const selected = new Set(Array.isArray(value) ? value : []);
            for (const option of node.options) option.selected = selected.has(option.value);
        } else node.value = value ?? "";
    }

    formValues(form) {
        const values = {};
        for (const [path, control] of this.controls) {
            if (!form || form.contains(control.node)) values[control.id] = this.values[path];
        }
        return values;
    }

    async changed(element, node, form, value) {
        await this.run(element.action, { node, form, value });
        if (form?.widgetDefinition?.change) await this.run(form.widgetDefinition.change, { node: form, form, value: this.formValues(form) });
        if (this.widget.change) await this.run(this.widget.change, { node: this.root, form: null, value: this.formValues() });
    }

    showError(error) {
        if (!this.error) return;
        this.error.textContent = error?.message || String(error);
        this.error.hidden = false;
    }

    async run(action, host) {
        if (!action) return;
        this.error.hidden = true;

        try {
            switch (action.type) {
                case "reset":
                    const single = [...this.controls.values()].some((entry) => entry.node === host.node);
                    for (const [path, control] of this.controls) {
                        if (single && control.node !== host.node) continue;
                        if (host.form && !host.form.contains(control.node)) continue;
                        this.values[path] = structuredClone(this.defaults[path]);
                        this.setControl(control.node, this.values[path]);
                    }
                    break;
                case "submit":
                    if (host.form && !host.form.reportValidity()) return;
                    await this.context.send(JSON.stringify({ action_id: action.action_id, surface: action.surface, value: host.value ?? this.formValues(host.form) }));
                    break;
                case "send":
                    await this.context.send(action.content, action.reply_to_id);
                    break;
                case "open_url":
                    window.open(this.url(action.url), "_blank", "noopener,noreferrer");
                    break;
                case "copy":
                    await navigator.clipboard.writeText(action.text);
                    break;
                case "log":
                    console.log(action.text);
                    break;
                case "http": {
                    const method = action.method || "GET";
                    const headers = new Headers(action.headers || {});
                    if (action.body != null && !headers.has("content-type")) headers.set("Content-Type", "application/json");
                    const response = await window.nimContext.fetch(this.url(action.url), {
                        method,
                        headers,
                        ...(action.body == null ? {} : { body: JSON.stringify(action.body) }),
                    });
                    if (!response.ok) throw new Error(`Request failed (HTTP ${response.status}).`);
                    break;
                }
                case "open_dialog":
                    this.openDialog(action);
                    break;
                default:
                    throw new Error(`Unsupported widget action: ${action.type || "unknown"}.`);
            }
        } catch (error) {
            this.showError(error);
        }
    }

    openDialog(action) {
        const dialog = document.createElement("dialog");
        const close = document.createElement("button");
        dialog.className = "nim-widget-dialog nim-widget";
        dialog.setAttribute("autofocus", "");
        close.type = "button";
        close.textContent = "Close";
        close.addEventListener("click", () => dialog.close());
        this.renderElements(action.header, dialog, null, "dialog.header");
        this.renderElements(action.body, dialog, null, "dialog.body");
        this.renderElements(action.footer, dialog, null, "dialog.footer");
        dialog.append(close);
        dialog.addEventListener("close", () => {
            for (const [id, control] of this.controls) {
                if (dialog.contains(control.node)) this.controls.delete(id);
            }
            dialog.remove();
        }, { once: true });
        this.root.append(dialog);
        dialog.showModal();
    }
});
