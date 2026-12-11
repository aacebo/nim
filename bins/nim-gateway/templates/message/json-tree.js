window.nimJsonTree = {
    root(value, expanded, changed) {
        if (value === null || typeof value !== "object") return this.node("", value, [], expanded, changed);

        const detail = document.createElement("details");
        const summary = document.createElement("summary");
        const children = document.createElement("div");
        detail.open = expanded ? expanded.has("[]") : true;
        summary.textContent = Array.isArray(value) ? `Array(${value.length})` : `{${Object.keys(value).length} properties}`;
        children.className = "message-json-children";
        for (const [key, child] of Object.entries(value)) children.append(this.node(key, child, [key], expanded, changed));
        if (expanded || changed) detail.addEventListener("toggle", () => {
            if (detail.open) expanded?.add("[]");
            else expanded?.delete("[]");
            changed?.();
        });
        detail.append(summary, children);
        return detail;
    },

    node(key, value, path, expanded, changed) {
        if (value !== null && typeof value === "object") {
            const detail = document.createElement("details");
            const summary = document.createElement("summary");
            const name = document.createElement("span");
            const kind = document.createElement("span");
            const children = document.createElement("div");
            const id = JSON.stringify(path);
            detail.open = expanded?.has(id) || false;
            name.textContent = `${key}:`;
            kind.textContent = Array.isArray(value) ? `Array(${value.length})` : `{${Object.keys(value).length} properties}`;
            summary.append(name, kind);
            children.className = "message-json-children";
            for (const [childKey, child] of Object.entries(value)) {
                children.append(this.node(childKey, child, [...path, childKey], expanded, changed));
            }
            if (expanded || changed) detail.addEventListener("toggle", () => {
                if (detail.open) expanded?.add(id);
                else expanded?.delete(id);
                changed?.();
            });
            detail.append(summary, children);
            return detail;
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
