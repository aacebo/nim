function nimEventContent(event) {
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

    return output;
}

function nimEventList(events, formatDate, groupSequential = true) {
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

            row.append(nimEventContent(event));
        });
        return row;
    };

    for (let start = 0; start < events.length;) {
        let end = start + 1;
        while (groupSequential && end < events.length && events[end].name === events[start].name) end++;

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
}

function nimTaskEvents(task, eventCount, formatDate, initialEvents) {
    const row = document.createElement("details");
    const summary = document.createElement("summary");
    const name = document.createElement("span");
    const count = document.createElement("span");
    const chevron = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    row.className = "message-task-row";
    name.className = "message-task-name";
    name.textContent = task.name;
    count.className = "message-task-status";
    count.textContent = `${eventCount} ${eventCount === 1 ? "event" : "events"}`;
    chevron.classList.add("message-task-chevron");
    chevron.setAttribute("viewBox", "0 0 24 24");
    chevron.setAttribute("aria-hidden", "true");
    chevron.innerHTML = '<path d="m9 6 6 6-6 6"></path>';
    summary.append(name, count, chevron);
    row.append(summary);
    let controller;
    row.disposeTaskEvents = () => {
        controller?.abort();
        row.querySelector(":scope > .message-task-events")?.remove();
    };
    row.addEventListener("toggle", async () => {
        row.disposeTaskEvents();
        if (!row.open) return;
        controller = new AbortController();
        const signal = controller.signal;
        const list = document.createElement("div");
        list.className = "message-task-events";
        list.textContent = "Loading events…";
        row.append(list);
        try {
            let page = initialEvents;
            if (!page) {
                const query = new URLSearchParams({ limit: "20", direction: "desc" });
                const response = await window.nimContext.fetch(`/tasks/${encodeURIComponent(task.id)}/events?${query}`, { signal });
                if (!response.ok) throw new Error("Unable to load events.");
                page = await response.json();
            }
            const groups = [...page.data].reverse();
            const groupCursor = (entry) => window.nimCursor({ id: entry.type === "group" ? entry.first_id : entry.id, created_at: entry.created_at });
            let cursor = page.next && page.data.length ? groupCursor(page.data.at(-1)) : null;
            if (signal.aborted || !row.open || !row.isConnected) return;
            list.replaceChildren();
            if (!groups.length) list.textContent = "No events for this task.";
            const eventDetail = (group) => {
                const detail = document.createElement("details");
                const header = document.createElement("summary");
                const label = document.createElement("span");
                const value = document.createElement("span");
                const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                detail.className = group.type === "group" ? "message-task-row message-task-stack" : "message-task-row";
                label.className = "message-task-name";
                label.textContent = group.name;
                value.className = "message-task-status";
                value.textContent = group.type === "group" ? `${group.count} events` : formatDate(group.created_at);
                icon.classList.add("message-task-chevron");
                icon.setAttribute("viewBox", "0 0 24 24");
                icon.setAttribute("aria-hidden", "true");
                icon.innerHTML = '<path d="m9 6 6 6-6 6"></path>';
                if (group.type === "group") {
                    const stack = document.createElement("span");
                    stack.className = "message-task-stack-icon";
                    stack.setAttribute("aria-hidden", "true");
                    header.append(stack);
                }
                header.append(label, value, icon);
                detail.append(header);
                let loading;
                detail.addEventListener("toggle", async () => {
                    loading?.abort();
                    detail.querySelector(":scope > .message-task-events, :scope > .message-task-output")?.remove();
                    if (!detail.open) return;
                    loading = new AbortController();
                    const request = loading;
                    signal.addEventListener("abort", () => request.abort(), { once: true, signal: request.signal });
                    const content = document.createElement("div");
                    content.className = "message-task-events";
                    detail.append(content);
                    const first = group.type === "event" ? group.id : group.first_id;
                    const last = group.type === "event" ? group.id : group.last_id;
                    const url = `/tasks/${encodeURIComponent(task.id)}/events/${encodeURIComponent(first)}/${encodeURIComponent(last)}`;
                    const more = document.createElement("button");
                    more.type = "button";
                    more.textContent = "Load more";
                    let cursor;
                    let pending = false;
                    let observer;
                    request.signal.addEventListener("abort", () => observer?.disconnect(), { once: true });
                    const load = async () => {
                        if (pending || request.signal.aborted) return;
                        pending = true;
                        observer?.disconnect();
                        more.disabled = true;
                        more.textContent = "Loading events…";
                        try {
                            const query = new URLSearchParams({ limit: "50", direction: "asc" });
                            if (cursor) query.set("cursor", cursor);
                            const result = await window.nimContext.fetch(`${url}?${query}`, { signal: request.signal });
                            if (!result.ok) throw new Error("Unable to load events.");
                            const page = await result.json();
                            if (request.signal.aborted || !detail.open || !detail.isConnected) return;
                            if (group.type === "event") {
                                if (!page.data.length) throw new Error("Unable to load event.");
                                content.replaceWith(nimEventContent(page.data[0]));
                            } else {
                                more.before(nimEventList(page.data, formatDate, false));
                                if (page.next && page.data.length) {
                                    cursor = window.nimCursor(page.data.at(-1));
                                    more.disabled = false;
                                    more.textContent = "Load more";
                                    observer?.observe(more);
                                } else {
                                    more.remove();
                                }
                            }
                        } catch (error) {
                            if (!request.signal.aborted) {
                                more.disabled = false;
                                more.textContent = "Retry loading events";
                                if (!more.isConnected) content.append(more);
                            }
                        } finally {
                            pending = false;
                        }
                    };
                    more.addEventListener("click", load, { signal: request.signal });
                    content.append(more);
                    if (group.type === "group" && "IntersectionObserver" in window) {
                        observer = new IntersectionObserver((entries) => {
                            if (entries.some((entry) => entry.isIntersecting)) void load();
                        }, { root: detail.closest(".message-view-body") });
                    }
                    await load();
                });
                return detail;
            };
            for (const group of groups) list.append(eventDetail(group));
            const body = row.closest(".message-view-body");
            let pending = false;
            let failed = false;
            const loadOlder = async () => {
                if (!cursor || pending || failed || signal.aborted || !body) return;
                pending = true;
                try {
                    const query = new URLSearchParams({ limit: "20", direction: "desc", cursor });
                    const result = await window.nimContext.fetch(`/tasks/${encodeURIComponent(task.id)}/events?${query}`, { signal });
                    if (!result.ok) throw new Error("Unable to load events.");
                    const page = await result.json();
                    if (signal.aborted || !row.open || !row.isConnected) return;
                    const height = body.scrollHeight;
                    const older = [...page.data].reverse();
                    for (const group of older.reverse()) list.prepend(eventDetail(group));
                    cursor = page.next && page.data.length ? groupCursor(page.data.at(-1)) : null;
                    body.scrollTop += body.scrollHeight - height;
                } catch (error) {
                    if (!signal.aborted) {
                        failed = true;
                        const retry = document.createElement("button");
                        retry.type = "button";
                        retry.textContent = "Retry loading events";
                        retry.onclick = () => { retry.remove(); failed = false; void loadOlder(); };
                        list.prepend(retry);
                    }
                } finally {
                    pending = false;
                    if (!failed && cursor && body.scrollHeight <= body.clientHeight) queueMicrotask(loadOlder);
                }
            };
            body?.addEventListener("scroll", () => {
                const top = list.getBoundingClientRect().top - body.getBoundingClientRect().top;
                if (top >= -16 && top <= 16 && row.open) void loadOlder();
            }, { signal });
            if (body && body.scrollHeight <= body.clientHeight) void loadOlder();
        } catch (error) {
            if (!signal.aborted) list.textContent = error.message || "Unable to load events.";
        }
    });
    return row;
}

customElements.define("nim-task-list", class extends HTMLElement {
    disconnectedCallback() {
        this.disposeTaskList?.();
        this.querySelectorAll(".message-task-row").forEach((row) => row.disposeTaskEvents?.());
    }

    configure(tasks, next, url, formatDate, count = tasks.length) {
        const list = this;
        const controller = new AbortController();
        const signal = controller.signal;
        let cursor = next && tasks.length ? window.nimCursor(tasks[0]) : null;
        let hasMore = Boolean(cursor) || !tasks.length && count > 0;
        let pending = false;
        let failed = false;
        list.disposeTaskList = () => controller.abort();
        const append = (task) => {
            const events = Array.isArray(task.events) ? task.events : null;
            const count = events ? events.reduce((total, event) => total + (event.type === "group" ? event.count : 1), 0) : task.events || 0;
            const page = events ? { data: [...events].reverse(), next: null } : null;
            return nimTaskEvents(task, count, formatDate, page);
        };
        for (const task of tasks) list.append(append(task));

        const load = async () => {
            if (!hasMore || pending || failed || signal.aborted) return;
            const body = list.closest(".message-view-body");
            if (!body) return;
            pending = true;
            try {
                const query = new URLSearchParams({ limit: "10", direction: "desc" });
                if (cursor) query.set("cursor", cursor);
                const response = await window.nimContext.fetch(`${url}?${query}`, { signal });
                if (!response.ok) throw new Error("Unable to load tasks.");
                const page = await response.json();
                if (signal.aborted || !list.isConnected) return;
                const height = body.scrollHeight;
                for (const task of page.data) list.prepend(append(task));
                cursor = page.next && page.data.length ? window.nimCursor(page.data.at(-1)) : null;
                hasMore = Boolean(cursor);
                body.scrollTop += body.scrollHeight - height;
            } catch (error) {
                if (!signal.aborted) {
                    failed = true;
                    const retry = document.createElement("button");
                    retry.type = "button";
                    retry.textContent = "Retry loading tasks";
                    retry.onclick = () => { retry.remove(); failed = false; void load(); };
                    list.prepend(retry);
                }
            } finally {
                pending = false;
                if (!failed && hasMore && body.scrollHeight <= body.clientHeight) queueMicrotask(load);
            }
        };

        queueMicrotask(() => {
            const body = list.closest(".message-view-body");
            if (!body || signal.aborted) return;
            body.addEventListener("scroll", () => { if (body.scrollTop <= 16) void load(); }, { signal });
            if (body.scrollHeight <= body.clientHeight) void load();
        });
    }
});
