window.nimJsonTree = {
    root(value, expanded, changed) {
        if (value === null || typeof value !== "object") return this.node("", value, [], expanded, changed);

        return this.branch("", value, [], expanded ?? new Set(["[]"]), changed);
    },

    branch(key, value, path, expanded, changed) {
        const detail = document.createElement("details");
        const summary = document.createElement("summary");
        const children = document.createElement("div");
        const id = JSON.stringify(path);
        detail.open = expanded.has(id);

        if (path.length) {
            const name = document.createElement("span");
            const kind = document.createElement("span");
            name.textContent = `${key}:`;
            kind.textContent = Array.isArray(value) ? `Array(${value.length})` : `{${Object.keys(value).length} properties}`;
            summary.append(name, kind);
        } else {
            summary.textContent = Array.isArray(value) ? `Array(${value.length})` : `{${Object.keys(value).length} properties}`;
        }

        children.className = "message-json-children";
        const render = (notify = true) => {
            if (detail.open) {
                expanded.add(id);
                if (!children.hasChildNodes()) {
                    for (const [childKey, child] of Object.entries(value)) {
                        children.append(this.node(childKey, child, [...path, childKey], expanded, changed));
                    }
                }
            } else {
                expanded.delete(id);
                children.replaceChildren();
            }

            if (notify) changed?.();
        };

        detail.append(summary, children);
        if (detail.open) render(false);
        detail.addEventListener("toggle", () => render());
        return detail;
    },

    node(key, value, path, expanded, changed) {
        if (value !== null && typeof value === "object") {
            return this.branch(key, value, path, expanded ?? new Set(), changed);
        }

        const line = document.createElement("div");
        const name = document.createElement("span");
        const content = document.createElement("span");
        line.className = "message-json-value";
        name.textContent = key ? `${key}:` : "";
        content.textContent = value === null ? "null" : typeof value === "string" ? `"${value}"` : String(value);
        content.dataset.type = value === null ? "null" : typeof value;
        line.append(name, content);
        return line;
    },
};
