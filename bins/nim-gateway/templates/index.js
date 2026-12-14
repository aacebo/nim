window.nimCursor = (item) => {
    const id = /^[a-z_]+_([0-9a-f]{32})$/i.exec(item.id);
    const timestamp = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2})(?:\.(\d{1,9}))?(Z|[+-]\d{2}:\d{2})$/.exec(item.created_at);
    if (!id || !timestamp) throw new Error("Invalid paging cursor");

    const milliseconds = Date.parse(`${timestamp[1]}${timestamp[3]}`);
    if (!Number.isFinite(milliseconds)) throw new Error("Invalid paging cursor");

    const bytes = new Uint8Array(12);
    const view = new DataView(bytes.buffer);
    view.setBigInt64(0, BigInt(milliseconds / 1000));
    view.setUint32(8, Number((timestamp[2] || "").padEnd(9, "0")));
    return id[1].toLowerCase() + Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
};

window.nimContext = (() => {
    const events = new EventTarget();
    const preference = "nim.location.enabled";
    let enabled = false;
    let location;
    let watch;
    let generation = 0;
    let permission;
    let pendingError;

    function remember(value) {
        try { localStorage.setItem(preference, String(value)); } catch {}
    }

    function notify(error) {
        if (error) pendingError = error;
        events.dispatchEvent(new CustomEvent("change", { detail: { enabled, active: !!location, error } }));
    }

    function disable(error, persist = true) {
        generation++;
        if (watch !== undefined) navigator.geolocation?.clearWatch(watch);
        watch = undefined;
        enabled = false;
        location = undefined;
        if (persist) remember(false);
        notify(error);
    }

    function enable() {
        if (enabled) return;
        if (!navigator.geolocation) {
            disable("Location is unavailable in this browser.");
            return;
        }

        enabled = true;
        remember(true);
        const current = ++generation;
        notify();

        try {
            watch = navigator.geolocation.watchPosition((position) => {
                if (!enabled || current !== generation) return;
                const coords = position.coords;
                location = {
                    coords: {
                        latitude: coords.latitude,
                        longitude: coords.longitude,
                        accuracy: coords.accuracy,
                        altitude: coords.altitude ?? null,
                        altitude_accuracy: coords.altitudeAccuracy ?? null,
                        heading: coords.heading ?? null,
                        speed: coords.speed ?? null,
                        floor_level: coords.floorLevel ?? null,
                    },
                    timestamp: new Date(position.timestamp).toISOString(),
                };
                notify();
            }, () => {
                if (enabled && current === generation) disable("Unable to access your location.");
            });
        } catch {
            disable("Unable to access your location.");
        }
    }

    async function restore() {
        const current = generation;
        let remembered = false;
        try { remembered = localStorage.getItem(preference) === "true"; } catch {}
        if (!navigator.permissions?.query) return;

        try {
            const status = await navigator.permissions.query({ name: "geolocation" });
            if (permission) permission.removeEventListener("change", permissionChanged);
            permission = status;
            permission.addEventListener("change", permissionChanged);
            if (current !== generation) return;
            if (remembered && permission.state === "granted" && !enabled) enable();
            else if (remembered && permission.state !== "granted") disable("Location permission is not granted.");
        } catch {}
    }

    function permissionChanged() {
        if (enabled && (permission.state === "denied" || location && permission.state !== "granted")) {
            disable("Location permission was denied.");
        }
    }

    window.addEventListener("pagehide", () => {
        disable(undefined, false);
        permission?.removeEventListener("change", permissionChanged);
        permission = undefined;
    });
    window.addEventListener("pageshow", (event) => { if (event.persisted) void restore(); });
    void restore();

    return {
        events,
        get enabled() { return enabled; },
        get active() { return !!location; },
        takeError() { const error = pendingError; pendingError = undefined; return error; },
        toggle() { if (enabled) disable(); else enable(); },
        fetch(input, options = {}) {
            const url = new URL(input instanceof Request ? input.url : input, window.location.href);
            if (url.origin !== window.location.origin) return fetch(input, options);
            const headers = new Headers(options.headers ?? (input instanceof Request ? input.headers : undefined));
            if (navigator.language) headers.set("x-language", navigator.language);
            try {
                const timezone = Intl.DateTimeFormat().resolvedOptions().timeZone;
                if (timezone) headers.set("x-timezone", timezone);
            } catch {}
            if (enabled && location) headers.set("x-location", JSON.stringify(location));
            else headers.delete("x-location");
            return fetch(input, { ...options, headers });
        },
    };
})();

const socketUrl = new URL("/web/connect", window.location.href);
socketUrl.protocol = window.location.protocol === "https:" ? "wss:" : "ws:";
class NimSocket extends EventTarget {
    constructor(url) {
        super();
        this.url = url;
        this.binaryType = "arraybuffer";
        this.retryDelay = 1000;
        this.connected = false;
        this.activeResponses = new Map();
        this.connect();
    }

    connect() {
        const connection = new WebSocket(this.url);
        connection.binaryType = this.binaryType;
        connection.addEventListener("open", () => {
            this.retryDelay = 1000;
            this.connected = true;
            this.dispatchEvent(new Event("open"));
        });
        connection.addEventListener("message", (event) => {
            try {
                const payload = typeof event.data === "string" ? event.data : new TextDecoder().decode(event.data);
                const signal = JSON.parse(payload);
                const content = signal.content?.content?.json ?? signal.content;

                if (signal.subject === "nim.message.response.started" && content?.request_id && content?.chat_id === activeChatId) {
                    this.activeResponses.set(content.request_id, signal);
                } else if (signal.subject === "nim.message.response.completed" && content?.reply_to_id) {
                    const active = this.activeResponses.get(content.reply_to_id)?.content?.content?.json;
                    if (!active?.task_id || !content.task_id || active.task_id === content.task_id) this.activeResponses.delete(content.reply_to_id);
                } else if (["nim.message.response.failed", "nim.message.response.cancelled"].includes(signal.subject) && (content?.request?.id || content?.id)) {
                    const id = content.request?.id || content.id;
                    const active = this.activeResponses.get(id)?.content?.content?.json;
                    if (!active?.task_id || !content.task_id || active.task_id === content.task_id) this.activeResponses.delete(id);
                }
            } catch {}

            this.dispatchEvent(new MessageEvent("message", { data: event.data }));
        });
        connection.addEventListener("close", () => {
            this.connected = false;
            this.dispatchEvent(new Event("close"));
            setTimeout(() => this.connect(), this.retryDelay);
            this.retryDelay = Math.min(this.retryDelay * 2, 30000);
        });
    }
}

const socket = new NimSocket(socketUrl);
const pendingMemorySignals = [];
let memorySignalsOverflowed = false;
const devEvents = [];
let nextDevEvent = 0;
let activeChatId;

function setActiveChat(id) {
    if (activeChatId === id) return;
    activeChatId = id;
    for (let index = devEvents.length - 1; index >= 0; index--) {
        if (devEvents[index].chatScoped) devEvents.splice(index, 1);
    }
    socket.activeResponses.clear();
    document.dispatchEvent(new Event("nim-dev-events"));
}
let scrollbarHover;
const scrollbarRest = [213, 220, 229, 0.2];
const scrollbarHighlight = [221, 228, 237, 0.36];
const scrollbarColors = new WeakMap();
const scrollbarFrames = new WeakMap();

function scrollbarColor([red, green, blue, alpha]) {
    return `rgb(${red} ${green} ${blue} / ${alpha})`;
}

function animateScrollbarColor(element, target) {
    cancelAnimationFrame(scrollbarFrames.get(element));
    const source = scrollbarColors.get(element) ?? scrollbarRest;
    const start = performance.now();

    function frame(now) {
        const progress = Math.min(1, (now - start) / 180);
        const eased = progress * progress * (3 - 2 * progress);
        const color = source.map((channel, index) => channel + (target[index] - channel) * eased);
        scrollbarColors.set(element, color);
        element.style.setProperty("--scrollbar-thumb", scrollbarColor(color));

        if (progress < 1) scrollbarFrames.set(element, requestAnimationFrame(frame));
        else if (target === scrollbarRest) element.style.removeProperty("--scrollbar-thumb");
    }

    scrollbarFrames.set(element, requestAnimationFrame(frame));
}

function setScrollbarHover(element) {
    if (scrollbarHover === element) return;
    if (scrollbarHover) animateScrollbarColor(scrollbarHover, scrollbarRest);
    scrollbarHover = element;
    if (scrollbarHover) animateScrollbarColor(scrollbarHover, scrollbarHighlight);
}

function scrollbarAtPointer(event) {
    const seen = new Set();

    for (const target of document.elementsFromPoint(event.clientX, event.clientY)) {
        for (let element = target; element instanceof HTMLElement && !seen.has(element); element = element.parentElement) {
            seen.add(element);
            const style = getComputedStyle(element);
            const rect = element.getBoundingClientRect();
            const vertical = element.scrollHeight > element.clientHeight
                && /auto|scroll|overlay/.test(style.overflowY)
                && event.clientX >= rect.right - 10 && event.clientX <= rect.right;
            const horizontal = element.scrollWidth > element.clientWidth
                && /auto|scroll|overlay/.test(style.overflowX)
                && event.clientY >= rect.bottom - 10 && event.clientY <= rect.bottom;

            if (vertical || horizontal) return element;
        }
    }
}

document.addEventListener("pointermove", (event) => setScrollbarHover(scrollbarAtPointer(event)), { passive: true });
document.addEventListener("pointerout", (event) => {
    if (!event.relatedTarget) setScrollbarHover();
}, { passive: true });
document.addEventListener("click", (event) => {
    const dialog = event.target;
    if (!(dialog instanceof HTMLDialogElement) || !dialog.open) return;
    const bounds = dialog.getBoundingClientRect();
    if (event.clientX < bounds.left || event.clientX > bounds.right || event.clientY < bounds.top || event.clientY > bounds.bottom) {
        dialog.close();
    }
});
socket.addEventListener("message", (event) => {
    try {
        const signal = JSON.parse(typeof event.data === "string" ? event.data : new TextDecoder().decode(event.data));
        const subject = typeof signal.subject === "string" ? signal.subject : "Event";
        const parts = subject.split(".").filter(Boolean);
        if (parts[0] === "nim") parts.shift();
        const chatScoped = subject.startsWith("nim.message.") || subject.startsWith("nim.chat.");
        const body = signal.content?.content?.json ?? signal.content;
        const eventChatId = body?.chat_id ?? body?.request?.chat_id ?? body?.chat?.id;
        const messageId = Array.isArray(body) ? body[0] : body?.message_id ?? body?.request_id ?? body?.request?.id
            ?? (typeof body?.id === "string" && body.id.startsWith("message_") ? body.id : undefined);
        const controller = document.querySelector("nim-chat")?.controller;
        const matchesChat = eventChatId ? eventChatId === activeChatId : messageId && controller?.hasMessage(messageId);
        if (!chatScoped || matchesChat) devEvents.unshift({
            key: nextDevEvent++,
            date: new Date().toISOString(),
            time: new Date().toLocaleTimeString(),
            subject,
            label: parts.map((part) => part.replaceAll("_", " ")).join(" / ") || "Event",
            content: signal.content ?? null,
            chatScoped,
        });
        if (devEvents.length > 100) devEvents.pop();
        document.dispatchEvent(new Event("nim-dev-events"));
        if (!signal.subject?.startsWith("nim.memory.")) return;
        if (!document.querySelector("nim-memory")?.controller) {
            pendingMemorySignals.push(signal);
            if (pendingMemorySignals.length > 1000) {
                pendingMemorySignals.shift();
                memorySignalsOverflowed = true;
            }
        }
        if (signal.subject === "nim.memory.created") window.dispatchEvent(new Event("memory-available"));
    } catch {}
});

const viewAssets = {
    artifact: {
        css: ["message/json-tree.css?v=1", "message/message.css?v=60", "artifact/artifact.css?v=15"],
        js: ["https://unpkg.com/marked@15.0.7/marked.min.js", "https://unpkg.com/dompurify@3.2.6/dist/purify.min.js", "message/json-tree.js?v=1", "message/events.js?v=8", "artifact/artifact.js?v=18"],
    },
    chat: {
        css: ["message/json-tree.css?v=1", "chat/transcript/transcript.css?v=76", "chat/chat.css?v=58", "widget/widget.css"],
        js: [
            "https://unpkg.com/marked@15.0.7/marked.min.js",
            "https://unpkg.com/dompurify@3.2.6/dist/purify.min.js",
            "message/json-tree.js?v=1",
            "widget/widget.js?v=3",
            "chat/transcript/activity.js?v=1",
            "chat/transcript/message.js?v=1",
            "chat/transcript/transcript.js?v=76",
            "chat/composer.js?v=1",
            "chat/composer_view.js?v=1",
            "chat/history/history.js?v=1",
            "chat/chat.js?v=125",
        ],
    },
    memory: {
        css: ["memory/timeline/timeline.css", "memory/graph/graph.css?v=3", "memory/details/details.css?v=2", "memory/memory.css?v=4"],
        js: ["https://unpkg.com/marked@15.0.7/marked.min.js", "https://unpkg.com/dompurify@3.2.6/dist/purify.min.js", "memory/timeline/timeline.js?v=1", "memory/graph/graph.js?v=1", "memory/details/details.js?v=4", "memory/memory.js?v=15"],
    },
    "dev-tools": { css: ["dev-tools/dev-tools.css?v=10"], js: ["dev-tools/dev-tools.js?v=11"] },
};
const viewLoads = new Map();
const assetLoads = new Map();
let chatViewAbort;
let chatViewKey;

function loadAsset(path, type) {
    if (assetLoads.has(path)) return assetLoads.get(path);
    const load = new Promise((resolve, reject) => {
        const element = document.createElement(type === "css" ? "link" : "script");
        const url = path.startsWith("http") ? path : `/web/views/${path}`;
        if (type === "css") {
            element.rel = "stylesheet";
            element.href = url;
        } else {
            element.src = url;
        }
        element.onload = resolve;
        element.onerror = () => { element.remove(); reject(new Error(`Unable to load ${path}`)); };
        document.head.append(element);
    });
    assetLoads.set(path, load);
    load.catch(() => assetLoads.delete(path));
    return load;
}

window.nimRenderMarkdown = (content) => {
    const renderer = new marked.Renderer();
    renderer.html = () => "";
    const code = renderer.code.bind(renderer);
    renderer.code = (token) => {
        const language = (token.lang || "").trim().split(/\s+/, 1)[0].toLowerCase();
        const fence = token.raw?.match(/^ {0,3}(`{3,}|~{3,})[^\n]*\n/);
        if (language === "mermaid" && fence) {
            const closing = new RegExp(`^ {0,3}${fence[1][0]}{${fence[1].length},}[ \\t]*(?:\\r?\\n|$)`, "m");
            if (closing.test(token.raw.slice(fence[0].length))) {
                return `<nim-mermaid data-source="${encodeURIComponent(token.text)}">${code(token)}</nim-mermaid>`;
            }
        }

        if (!/^[a-z0-9_+#.-]+$/.test(language) || !window.hljs?.getLanguage(language) || token.escaped) return code(token);

        try {
            const highlighted = window.hljs.highlight(token.text.replace(/\n$/, ""), { language, ignoreIllegals: true }).value;
            return `<pre><code class="hljs language-${language}">${highlighted}\n</code></pre>\n`;
        } catch {
            return code(token);
        }
    };
    return DOMPurify.sanitize(marked.parse(content, { gfm: true, renderer }), { ADD_TAGS: ["nim-mermaid"] });
};

function renderSummaryMarkdown(content) {
    return window.nimRenderMarkdown(content);
}

async function loadArtifactView() {
    await Promise.all(viewAssets.artifact.css.map((path) => loadAsset(path, "css")));
    await loadAsset("https://cdnjs.cloudflare.com/ajax/libs/highlight.js/11.11.1/highlight.min.js", "js").catch(() => {});
    for (const path of viewAssets.artifact.js) await loadAsset(path, "js");
}

async function openArtifactView(id, trigger) {
    await loadArtifactView();
    const response = await fetch(`/web/views/artifacts/${encodeURIComponent(id)}`);
    if (!response.ok) throw new Error("Unable to load artifact details");
    const documentView = new DOMParser().parseFromString(await response.text(), "text/html");
    const template = documentView.getElementById("artifact-template");
    if (!template) throw new Error("Artifact details are unavailable");
    document.getElementById("artifact-template")?.remove();
    document.querySelector("nim-artifact")?.remove();
    document.body.append(template);
    const view = document.createElement("nim-artifact");
    document.body.append(view);
    view.open(trigger);
}

function loadView(name, path = name) {
    const key = `${name}:${path}`;
    if (viewLoads.has(key)) return viewLoads.get(key);
    if (name === "chat") {
        chatViewAbort?.abort();
        viewLoads.delete(chatViewKey);
        chatViewKey = key;
    }
    const controller = name === "chat" ? new AbortController() : undefined;
    if (controller) chatViewAbort = controller;
    const previousChat = name === "chat" ? document.querySelector("nim-chat")?.controller : null;
    const load = (async () => {
        const response = await fetch(path.startsWith("/") ? path : `/web/views/${path}`, { signal: controller?.signal });
        if (!response.ok) throw new Error(`Unable to load ${name} view`);
        const documentView = new DOMParser().parseFromString(await response.text(), "text/html");
        if (controller?.signal.aborted) throw new DOMException("Chat view changed", "AbortError");
        const template = documentView.getElementById(`${name}-template`);
        if (!template) throw new Error(`Missing ${name} template`);
        document.getElementById(`${name}-template`)?.remove();
        document.body.append(template);
        const state = template.content.querySelector(".action-view")?.dataset ?? template.dataset;
        const hasArtifacts = name === "memory"
            ? JSON.parse(state?.state ?? "[]").some((record) => record.artifacts?.length)
            : name === "chat" && JSON.parse(state?.chat ?? "null")?.messages?.some((message) => message.artifacts?.length);
        if (hasArtifacts) {
            await loadArtifactView();
        }
        await Promise.all(viewAssets[name].css.map((path) => loadAsset(path, "css")));
        if (name === "chat" || name === "memory") {
            await loadAsset("https://cdnjs.cloudflare.com/ajax/libs/highlight.js/11.11.1/highlight.min.js", "js").catch(() => {});
        }
        for (const path of viewAssets[name].js) {
            await loadAsset(path, "js");
        }
        if (controller?.signal.aborted) throw new DOMException("Chat view changed", "AbortError");
        let element = document.querySelector(`nim-${name}`);
        if (name === "chat" && previousChat && element?.controller === previousChat) {
            const replacement = document.createElement("nim-chat");
            element.replaceWith(replacement);
            element = replacement;
        }
        if (!element || (name === "dev-tools" ? !element.querySelector("#dev-tools") : !element.controller)) {
            throw new Error(`Unable to initialize ${name} view`);
        }
    })();
    viewLoads.set(key, load);
    if (name === "chat") load.then(() => { if (viewLoads.get(key) === load) viewLoads.delete(key); }, () => {});
    load.catch(() => { if (viewLoads.get(key) === load) viewLoads.delete(key); });
    return load;
}

document.addEventListener("alpine:init", () => {
    Alpine.data("nimApp", () => ({
        hud: "idle",
        memoryDisabled: true,
        showChatForm: false,
        devToolsOpen: false,
        draft: "",
        responsePending: false,
        viewError: "",
        activeAction: null,
        suppressChatEntry: false,

        init() {
            this.memoryDisabled = this.$root.dataset.hasMemories !== "true";
            const path = window.location.pathname.replace(/^\/web/, "") || "/";
            if (path === "/memory") {
                void this.openRoute("memory").then(async () => {
                    const id = new URLSearchParams(window.location.search).get("memory");
                    if (id && !await this.memory?.reveal(id)) this.viewError = "Memory not found.";
                });
            } else if (path === "/chat" || path.startsWith("/chat/")) {
                const chatPath = path === "/chat" ? "chat" : `/web/view/chats/${path.slice("/chat/".length)}`;
                void this.openRoute("chat", chatPath, "Chat", path, false);
            }
            window.addEventListener("popstate", () => window.location.reload());
        },
        get chat() { return this.$root.querySelector("nim-chat")?.controller; },
        get memory() { return this.$root.querySelector("nim-memory")?.controller; },

        setHud(view) {
            if (this.hud === "memory" && view !== "memory") this.memory?.close();
            if (view !== "panel" || this.activeAction !== "chat") {
                this.chat?.closeDrawer();
            }
            document.documentElement.classList.toggle("chat-route", view === "panel" && this.activeAction === "chat");
            this.hud = view;
            this.showChatForm = view === "panel" && this.activeAction === "chat";
            this.chat?.renderChatTranscript();
        },
        toggleOrb() {
            if (this.hud === "idle") {
                this.setHud("hub");
                this.$nextTick(() => this.$root.querySelector("#chat-action").focus());
            } else if (this.hud === "panel") this.backToHub();
        },
        async chooseAction(action) {
            this.activeAction = action.id === "memory-action" ? "memory" : action.id === "chat-action" ? "chat" : "settings";
            const selected = this.activeAction;
            const title = action.textContent.trim();
            this.viewError = "";
            if (selected === "settings") return;
            if (selected === "chat") {
                try {
                    const response = await window.nimContext.fetch("/chats?limit=5");
                    const page = response.ok ? await response.json() : null;
                    const chat = page?.data?.[0];
                    if (typeof chat?.id === "string" && chat.id) {
                        await this.openRoute("chat", `/web/view/chats/${encodeURIComponent(chat.id)}`, title, `chat/${encodeURIComponent(chat.id)}`);
                        return;
                    }
                } catch {}
            }
            await this.openRoute(selected, selected === "chat" ? "chat" : "memory", title);
        },
        async openRoute(view, path = view, title = view === "chat" ? "Chat" : "Memory", urlPath = path, animate = true) {
            this.activeAction = view;
            this.viewError = "";
            if (view === "chat" && !animate) this.suppressChatEntry = true;
            try {
                await loadView(view, path);
            } catch (error) {
                if (error.name === "AbortError") return;
                console.error(error);
                this.viewError = "Unable to load the view. Please try again.";
                return;
            }
            if (view === "memory") {
                this.setHud("memory");
                await this.memory.open();
            } else {
                this.setHud("panel");
                this.chat.openAction(true, title);
            }
            const route = `/web/${urlPath.replace(/^\/+/, "")}`;
            if (window.location.pathname !== route) window.history.pushState({}, "", route);
            if (view === "chat" && !animate) {
                this.$nextTick(() => requestAnimationFrame(() => requestAnimationFrame(() => { this.suppressChatEntry = false; })));
            }
        },
        closeOrbHub() {
            this.setHud("idle");
            if (window.location.pathname !== "/web") window.history.pushState({}, "", "/web");
            this.$nextTick(() => this.$root.querySelector("#orb-trigger").focus());
        },
        backToHub() {
            this.setHud("hub");
            if (window.location.pathname !== "/web") window.history.pushState({}, "", "/web");
            const selector = this.activeAction === "memory" ? "#memory-action" : this.activeAction === "chat" ? "#chat-action" : "#hub-back";
            this.$nextTick(() => this.$root.querySelector(selector).focus());
        },
        setMemoryTopology(topology) { this.memory.setTopology(topology); },
        dismissMemoryDetails() { this.memory.dismissDetails(); },
        expandMemoryGraph() { this.memory.expandSelected(); },
        sendChatMessage() { return this.chat.submitChatMessage(); },
        selectChatFiles(event) { this.chat.handleChatFiles(event.target.files); },
        clearChatError() { this.chat.setChatError(""); },
        closeDevTools() {
            if (this.$refs.devTools?.open) this.$refs.devTools.close();
            this.devToolsOpen = false;
        },
        async handleKey(event) {
            if (event.isComposing) return;
            if (event.key === "F12") {
                event.preventDefault();
                if (!this.$refs.devTools?.open) {
                    try { await loadView("dev-tools"); }
                    catch (error) { console.error(error); this.viewError = "Unable to load developer tools. Please try again."; return; }
                    this.$refs.devTools.show();
                    this.$refs.devTools.dispatchEvent(new Event("dev-tools-open"));
                    this.devToolsOpen = true;
                    this.$refs.devTools.focus({ preventScroll: true });
                } else {
                    this.closeDevTools();
                }
            } else if (event.key === "Escape") {
                const dialog = document.querySelector("dialog:modal");
                if (dialog) dialog.close();
                else if (!this.chat?.dismissOverlayDrawer()) {
                    if (this.devToolsOpen) this.closeDevTools();
                    else if (this.hud === "memory") {
                        if (!this.memory.dismissDetails()) this.backToHub();
                    } else if (this.hud === "panel" && this.activeAction !== "chat") this.backToHub();
                    else if (this.hud === "hub") this.closeOrbHub();
                    else return;
                }
                event.preventDefault();
            }
        },
    }));
});
