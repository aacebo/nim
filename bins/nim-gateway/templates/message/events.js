window.nimEventList = (events, formatDate) => {
    const list = document.createDocumentFragment();
    const chevron = () => {
        const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
        icon.classList.add("message-task-chevron");
        icon.setAttribute("viewBox", "0 0 24 24");
        icon.setAttribute("aria-hidden", "true");
        icon.innerHTML = '<path d="m9 6 6 6-6 6"></path>';
        return icon;
    };
    const eventRow = (event) => {
        const row = document.createElement("details");
        const header = document.createElement("summary");
        const name = document.createElement("span");
        const timestamp = document.createElement("time");
        row.className = "message-task-row";
        name.className = "message-task-name";
        name.textContent = event.name;
        timestamp.className = "message-task-status";
        timestamp.textContent = formatDate(event.created_at);
        header.append(name, timestamp, chevron());
        row.append(header);
        row.addEventListener("toggle", () => {
            if (!row.open || row.children.length > 1) return;

            const output = document.createElement("div");
            output.className = "message-task-output";

            if (event.content?.type === "json") {
                const tree = document.createElement("div");
                tree.className = "message-json-tree";
                tree.tabIndex = 0;
                tree.append(window.nimJsonTree.root(event.content.json));
                output.append(tree);
            } else {
                const text = document.createElement("pre");
                text.textContent = event.content?.text || "";
                output.append(text);
            }

            row.append(output);
        });
        return row;
    };

    for (let start = 0; start < events.length;) {
        let end = start + 1;
        while (end < events.length && events[end].name === events[start].name) end++;

        if (end === start + 1) {
            list.append(eventRow(events[start]));
        } else {
            const row = document.createElement("details");
            const header = document.createElement("summary");
            const icon = document.createElement("span");
            const name = document.createElement("span");
            const count = document.createElement("span");
            const grouped = events.slice(start, end);
            row.className = "message-task-row message-task-stack";
            icon.className = "message-task-stack-icon";
            icon.setAttribute("aria-hidden", "true");
            name.className = "message-task-name";
            name.textContent = grouped[0].name;
            count.className = "message-task-status";
            count.textContent = `${grouped.length} events`;
            header.append(icon, name, count, chevron());
            row.append(header);
            row.addEventListener("toggle", () => {
                if (!row.open || row.children.length > 1) return;

                const children = document.createElement("div");
                children.className = "message-task-events";
                for (const event of grouped) children.append(eventRow(event));
                row.append(children);
            });
            list.append(row);
        }

        start = end;
    }

    return list;
};
