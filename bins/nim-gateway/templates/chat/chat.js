class ResponseStream {
    constructor(chatId, requestId, responseId, taskId) {
        this.chatId = chatId;
        this.taskId = taskId;
        this.requestId = requestId;
        this.responseId = responseId;
        this.createdAt = new Date().toISOString();
        this.sequence = 0;
        this.rounds = new Map();
        this.invalid = false;
        this.visible = false;
        this.status = "active";
    }

    transition(sequence, number, event) {
        if (this.status !== "active" || Number.isInteger(sequence) && sequence <= this.sequence) return "ignored";

        if (!Number.isInteger(sequence) || sequence !== this.sequence + 1) {
            this.invalid = true;
            this.status = "incomplete";
            this.rounds.clear();
            return "gap";
        }

        this.sequence = sequence;
        let bodyOnly = false;

        if (event?.type === "reset") this.rounds.delete(number);
        else if (event?.type === "replace") {
            const parts = event.content || [];
            const previous = this.rounds.get(number);
            const thinking = parts.find((part) => part.type === "thinking")?.thinking || "";
            const tool = parts.find((part) => part.type === "tool_call_delta")?.arguments ?? null;
            bodyOnly = parts.every((part) => part.type === "text" || part.type === "thinking")
                && thinking === (previous?.thinking || "") && tool === (previous?.tool ?? null)
                && !previous?.calls?.length && [...this.rounds].every(([round, value]) => round >= number || value.tool == null);

            for (const [round, value] of this.rounds) {
                if (round < number) value.tool = null;
            }

            this.rounds.set(number, {
                thinking,
                text: parts.find((part) => part.type === "text")?.text || "",
                tool,
            });
        } else if (event?.type === "append") {
            const round = this.rounds.get(number) || { thinking: "", text: "", tool: null };
            const part = event.content;
            bodyOnly = part?.type === "text";

            if (part?.type === "thinking") round.thinking += part.thinking || "";
            else if (part?.type === "text") round.text += part.text || "";
            else if (part?.type === "tool_call_start") round.tool = "";
            else if (part?.type === "tool_call_delta") round.tool = (round.tool || "") + (part.arguments || "");

            this.rounds.set(number, round);
        } else if (event?.type === "complete") {
            const round = this.rounds.get(number) || { thinking: "", text: "", tool: null };
            round.calls = event.response?.body?.tool_calls || [];
            round.tool = null;
            this.rounds.set(number, round);
        }

        if (bodyOnly) return "body";

        return ["reset", "complete"].includes(event?.type)
            || event?.type === "append" && event.content?.type === "tool_call_start" ? "immediate" : "scheduled";
    }
}

customElements.define("nim-chat", class extends HTMLElement {
    createView(host, signal) {
        const orbScene = document.querySelector(".orb-scene");
        const actionPanel = host.querySelector("#action-panel");
        const actionView = actionPanel.closest(".action-view");
        const chatForm = host.querySelector("#chat-form");
        const chatInput = host.querySelector("#chat-input");
        const chatRichInput = host.querySelector("#chat-rich-input");
        const chatFormatToggle = host.querySelector("#chat-format-toggle");
        const chatSend = host.querySelector("#chat-send");
        const chatAttach = host.querySelector("#chat-attach");
        const chatLocation = host.querySelector("#chat-location");
        const chatFiles = host.querySelector("#chat-files");
        const chatAttachments = host.querySelector("#chat-attachments");
        const chatAttachmentDrawer = host.querySelector("#chat-attachment-drawer");
        const chatDrawer = host.querySelector("#chat-drawer");
        const chatDrawerToggle = host.querySelector("#chat-drawer-toggle");
        const chatDrawerScrim = host.querySelector("#chat-drawer-scrim");
        const chatHistory = host.querySelector("#chat-history");
        let chatList = [];
        let chatListFrame;
        const chatListRows = new Map();
        const chatListTop = document.createElement("li");
        const chatListBottom = document.createElement("li");
        chatListTop.setAttribute("aria-hidden", "true");
        chatListBottom.setAttribute("aria-hidden", "true");
        const chatNew = host.querySelector("#chat-new");
        const pendingAttachments = [];
        const pendingArtifactEvents = new Map();
        let chatEditor;
        // Leave room for multipart headers within the gateway's 10 MiB request limit.
        const maxAttachmentSize = 10 * 1024 * 1024 - 64 * 1024;
        const textExtensions = /\.(txt|md|csv|json|log|ya?ml)$/i;
        const attachmentPaths = {
            image: "M3 3h18v18H3z M3 17l6-6 5 5 3-3 4 4 M16 7h.01",
            audio: "M9 18V5l11-2v13 M9 8l11-2 M9 18c0 2-6 3-6 0s6-2 6 0 M20 16c0 2-6 3-6 0s6-2 6 0",
            text: "M5 2h9l5 5v15H5z M14 2v6h5 M8 12h8 M8 16h8",
        };
        const chatError = host.querySelector("#chat-error");
        const chatHistoryStatus = host.querySelector("#chat-history-status");
        const initialState = host.querySelector(".action-view").dataset;
        const initialChatView = JSON.parse(initialState.chat);
        const initialChat = initialChatView?.chat ?? null;
        const initialMessages = initialChatView?.messages ?? [];
        const chatMessages = new Map(initialMessages.map((message) => [message.id, message]));
        const messageTasks = new Map();
        const historicalTasks = new Map();
        const activityLoads = new Map();
        const activityStates = new Map();
        const responseStatusLoads = new Map();
        const responseStatuses = new Map();
        let chatId = initialChat?.id;
        setActiveChat(chatId);

        initialMessages.length = 0;
        delete initialState.chat;

        const signalDecoder = new TextDecoder();
        const historyLimit = 25;
        const reasoningBackground = "radial-gradient(ellipse var(--orb-hue-inner-x, 50vmax) var(--orb-hue-inner-y, 50vmax) at var(--orb-center-x, 50%) var(--orb-center-y, 50%), var(--orb-reasoning-color, rgb(15 58 126 / 42%)), transparent), #02070f";
        let reasoningOverlay = orbScene.querySelector("#reasoning-background");

        if (!reasoningOverlay) {
            reasoningOverlay = document.createElement("div");
            reasoningOverlay.id = "reasoning-background";
            reasoningOverlay.style.cssText = `position:absolute;z-index:0;inset:0;pointer-events:none;background:${reasoningBackground};opacity:0;transition:opacity 900ms ease`;
            orbScene.prepend(reasoningOverlay);
        }
        for (const child of orbScene.children) {
            if (child !== reasoningOverlay) {
                child.style.position = "relative";
                child.style.zIndex = "1";
            }
        }

        let historyCursor;
        let historyOlder = true;
        let historyNewer = false;
        let historyDirection = "newer";
        let historyLoading = false;
        let historyError = false;
        let searchMessageId = new URLSearchParams(window.location.search).get("message");
        const searchCursors = new Set();
        let chatErrorTimer;
        let awaitingResponse = false;
        let activity;
        let activityTimer;
        const responseFailures = new Map();
        let activeTaskId;
        let activeResponseId;
        let recovering = true;
        let needsRecovery = false;
        let activeRecovery;
        const recoverySignals = [];
        const replayedEvents = new Set();
        const recoveredTasks = new Set();
        let pendingMessageEvents = [];
        const streamingResponses = new Map();
        const completedResponses = new Set();
        const incomingResponses = new Set();
        let orbCenterFrame;
        const drawerPreferenceKey = "nim.chat.drawer-open";
        const pushDrawer = matchMedia("(min-width: 701px) and (min-height: 421px)");
        const orbTrigger = orbScene.querySelector("#orb-trigger");
        const orbResizeObserver = new ResizeObserver(syncOrbCenter);
        orbResizeObserver.observe(orbTrigger);
        signal.addEventListener("abort", () => {
            orbScene.dataset.reasoning = "false";
            reasoningOverlay.style.opacity = "0";
            setActiveChat(undefined);
            chatMessages.clear();
            messageTasks.clear();
            historicalTasks.clear();
            for (const load of activityLoads.values()) load.abort();
            activityLoads.clear();
            activityStates.clear();
            activeRecovery?.abort();
            for (const load of responseStatusLoads.values()) load.abort();
            responseStatusLoads.clear();
            responseStatuses.clear();
            responseFailures.clear();
            streamingResponses.clear();
            completedResponses.clear();
            recoveredTasks.clear();
            incomingResponses.clear();
            pendingMessageEvents = [];
            pendingArtifactEvents.clear();
            chatListRows.clear();
            chatList = [];
            clearInterval(activityTimer);
            clearTimeout(chatErrorTimer);
            cancelAnimationFrame(orbCenterFrame);
            cancelAnimationFrame(chatListFrame);
            orbResizeObserver.disconnect();
            for (const attachment of pendingAttachments) {
                attachment.controller?.abort();
                if (attachment.preview) URL.revokeObjectURL(attachment.preview);
            }
        }, { once: true });

        function syncOrbCenter() {
            const sceneBounds = orbScene.getBoundingClientRect();
            const orbBounds = orbTrigger.getBoundingClientRect();
            orbScene.style.setProperty("--orb-center-x", `${orbBounds.left - sceneBounds.left + orbBounds.width / 2}px`);
            orbScene.style.setProperty("--orb-center-y", `${orbBounds.top - sceneBounds.top + orbBounds.height / 2}px`);
            orbScene.style.setProperty("--orb-hue-inner-x", `${orbBounds.width * 0.75}px`);
            orbScene.style.setProperty("--orb-hue-inner-y", `${orbBounds.height * 0.75}px`);
            orbScene.style.setProperty("--orb-hue-outer-x", `${orbBounds.width * 1.1}px`);
            orbScene.style.setProperty("--orb-hue-outer-y", `${orbBounds.height * 1.1}px`);
        }

        function followOrbCenter() {
            cancelAnimationFrame(orbCenterFrame);
            const end = performance.now() + 400;

            function frame(now) {
                syncOrbCenter();
                if (now < end) orbCenterFrame = requestAnimationFrame(frame);
            }

            orbCenterFrame = requestAnimationFrame(frame);
        }

        function syncOrbScale() {
            syncOrbCenter();
        }

        function saveDrawerPreference(open) {
            try { localStorage.setItem(drawerPreferenceKey, String(open)); } catch {}
        }

        function setDrawerOpen(open, save = true) {
            actionView.classList.toggle("drawer-open", open);
            orbScene.classList.toggle("chat-drawer-open", open);
            orbScene.classList.toggle("chat-drawer-push", open && pushDrawer.matches);
            syncOrbScale();
            followOrbCenter();
            chatDrawer.inert = !open;
            chatDrawerToggle.setAttribute("aria-expanded", String(open));
            chatDrawerToggle.setAttribute("aria-label", open ? "Close chat history" : "Open chat history");
            if (open && !chatListFrame) chatListFrame = requestAnimationFrame(renderChatList);
            if (save) saveDrawerPreference(open);
        }

        function closeDrawer() {
            saveDrawerPreference(actionView.classList.contains("drawer-open"));
            setDrawerOpen(false, false);
        }

        function dismissOverlayDrawer() {
            if (pushDrawer.matches || !actionView.classList.contains("drawer-open")) return false;
            setDrawerOpen(false);
            return true;
        }

        function restoreDrawer() {
            let drawerOpen;
            try { drawerOpen = localStorage.getItem(drawerPreferenceKey); } catch {}
            setDrawerOpen(drawerOpen === null || drawerOpen === undefined ? pushDrawer.matches : drawerOpen === "true", false);
        }

        function chatLabel(chat) {
            const content = chat.last_message?.content;
            return messageLabel(content, chat.summary);
        }

        function messageLabel(content, fallback = "") {
            if (content && !Array.isArray(content) && typeof content === "object" && content.role) content = content.content;
            const text = typeof content === "string" ? content : Array.isArray(content)
                ? content
                    .filter((part) => part?.type === "text" || part?.type === "url")
                    .map((part) => part.type === "text" ? part.text : part.url)
                    .join(" ") : "";
            return (text || fallback || "New chat").replace(/\s+/g, " ").trim();
        }

        function updateActiveChatPreview(message) {
            const chat = chatList.find((item) => item.id === chatId);
            if (chat) chat.last_message = { content: message.content };
            const link = chatHistory.querySelector('a[aria-current="page"]');
            if (link) link.textContent = messageLabel(message.content);
        }

        function renderChatList() {
            chatListFrame = 0;
            const rowHeight = 38;
            const start = Math.max(0, Math.floor(chatHistory.scrollTop / rowHeight) - 5);
            const end = Math.min(chatList.length, start + Math.ceil(chatHistory.clientHeight / rowHeight) + 10);
            chatListTop.style.height = `${start * rowHeight}px`;
            chatListBottom.style.height = `${(chatList.length - end) * rowHeight}px`;
            const nextRows = new Map();
            const rows = chatList.slice(start, end).map((chat) => {
                const item = chatListRows.get(chat.id) || document.createElement("li");
                const link = item.firstElementChild || document.createElement("a");
                link.href = `/web/chat/${encodeURIComponent(chat.id)}`;
                const label = chatLabel(chat);
                if (link.textContent !== label) link.textContent = label;
                if (chat.id === chatId) link.setAttribute("aria-current", "page");
                else link.removeAttribute("aria-current");
                if (!link.parentElement) item.append(link);
                nextRows.set(chat.id, item);
                return item;
            });
            const children = [chatListTop, ...rows, chatListBottom];
            for (let index = 0; index < children.length; index++) {
                if (chatHistory.children[index] !== children[index]) chatHistory.insertBefore(children[index], chatHistory.children[index] || null);
            }
            for (const child of [...chatHistory.children]) if (!children.includes(child)) child.remove();
            chatListRows.clear();
            for (const [id, row] of nextRows) chatListRows.set(id, row);
        }

        chatHistory.addEventListener("scroll", () => {
            if (!chatListFrame) chatListFrame = requestAnimationFrame(renderChatList);
        }, { signal });
        window.addEventListener("resize", () => {
            if (!chatListFrame) chatListFrame = requestAnimationFrame(renderChatList);
        }, { signal });

        async function loadChatList() {
            const query = new URLSearchParams({ limit: "50" });
            try {
                const response = await window.nimContext.fetch(`/chats?${query}`, { cache: "no-store", signal });
                if (!response.ok) return;
                const page = await response.json();
                if (signal.aborted) return;
                chatList = page.data;
                renderChatList();
            } catch (error) {
                if (!signal.aborted) throw error;
            }
        }

        chatDrawerToggle.addEventListener("click", () => setDrawerOpen(!actionView.classList.contains("drawer-open")), { signal });
        chatDrawerScrim.addEventListener("click", () => setDrawerOpen(false), { signal });
        chatNew.addEventListener("click", () => { window.location.assign("/web/chat"); }, { signal });
        pushDrawer.addEventListener("change", () => {
            orbScene.classList.toggle("chat-drawer-push", actionView.classList.contains("drawer-open") && pushDrawer.matches);
            syncOrbScale();
        }, { signal });
        window.addEventListener("resize", syncOrbScale, { signal });
        signal.addEventListener("abort", () => {
            cancelAnimationFrame(orbCenterFrame);
            orbResizeObserver.disconnect();
            orbScene.classList.remove("chat-drawer-open", "chat-drawer-push");
        }, { once: true });
        restoreDrawer();
        void loadChatList();

        function updateTranscriptInset() {
            const scroll = host.querySelector(".chat-scroll");
            const atBottom = scroll && scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop <= 2;

            actionView?.style.setProperty("--chat-composer-height", `${Math.ceil(actionPanel.getBoundingClientRect().height)}px`);

            if (atBottom) {
                const transcript = host.querySelector("nim-chat-transcript");
                transcript.scrollToBottom = true;
                transcript.scheduleScroll();
            }
        }

        const composerObserver = new ResizeObserver(updateTranscriptInset);
        composerObserver.observe(actionPanel);
        signal.addEventListener("abort", () => composerObserver.disconnect(), { once: true });
        requestAnimationFrame(updateTranscriptInset);

        function resizeChatInput() {
            if (chatInput.hidden) return;
            chatInput.style.height = "auto";
            chatInput.style.height = `${Math.min(chatInput.scrollHeight, 144)}px`;
            chatInput.style.overflowY = chatInput.scrollHeight > 144 ? "auto" : "hidden";
        }

        chatInput.addEventListener("input", resizeChatInput, { signal });
        function pasteChatInput(event) {
            if (chatInput.readOnly || !event.clipboardData) return false;
            const clipboard = event.clipboardData;
            const files = [...clipboard.items].filter((item) => item.kind === "file").map((item) => item.getAsFile()).filter(Boolean);

            if (files.length) {
                event.preventDefault();
                handleChatFiles(files);
                return true;
            }

            if (clipboard.files.length) {
                event.preventDefault();
                handleChatFiles(clipboard.files);
                return true;
            }

            const html = clipboard.getData("text/html");
            if (!html) return false;
            const documentView = new DOMParser().parseFromString(html, "text/html");
            const urls = [...new Set([...documentView.querySelectorAll("img[src]")].map((image) => image.getAttribute("src")))];

            for (const url of urls) {
                if (!/^(https?:|data:image\/)/i.test(url)) continue;
                const attachment = {
                    file: new File([], "Pasted image"), kind: "image", url, artifactId: null, status: "uploading", attempt: 0,
                };
                pendingAttachments.push(attachment);
                void uploadAttachment(attachment);
            }

            renderAttachments();
            return false;
        }

        chatInput.addEventListener("paste", pasteChatInput, { signal });
        chatInput.addEventListener("keydown", (event) => {
            if (chatEditor && (event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === "f") {
                event.preventDefault();
                chatFormatToggle.click();
                return;
            }

            if (event.isComposing || event.key !== "Enter" || event.shiftKey) return;
            event.preventDefault();
            void submitChatMessage();
        }, { signal });

        if (chatRichInput && chatFormatToggle) void window.createChatComposer({ element: chatRichInput, input: chatInput,
            toggle: chatFormatToggle, signal, submit: submitChatMessage, paste: pasteChatInput, resize: resizeChatInput }).then((editor) => {
            if (!editor || signal.aborted) return;
            const focused = document.activeElement === chatInput;
            chatEditor = editor;
            editor.setEditable(!chatInput.readOnly, false);
            chatInput.hidden = true;
            chatRichInput.hidden = false;
            chatFormatToggle.hidden = false;
            if (focused) editor.commands.focus("end");
            updateTranscriptInset();
        }).catch(() => { chatRichInput.replaceChildren(); });

        async function openMessageView(id, trigger) {
            const response = await fetch(`/web/views/messages/${encodeURIComponent(id)}`, { signal });
            if (!response.ok) throw new Error("Unable to load message details");
            const documentView = new DOMParser().parseFromString(await response.text(), "text/html");
            if (signal.aborted) return;
            const template = documentView.getElementById("message-template");
            if (!template) throw new Error("Message details are unavailable");
            document.getElementById("message-template")?.remove();
            document.querySelector("nim-message")?.remove();
            document.body.append(template);
            await Promise.all([loadAsset("message/message.css?v=57", "css"), loadAsset("message/events.js?v=6", "js"), loadAsset("message/message.js?v=46", "js")]);
            if (signal.aborted) return;
            const view = document.createElement("nim-message");
            document.body.append(view);
            view.open(trigger);
        }

        host.addEventListener("nim-message-inspect", (event) => {
            void openMessageView(event.detail.id, event.detail.trigger).catch(() => setChatError("Unable to load message details."));
        }, { signal });
        host.addEventListener("nim-chat-history", () => { void loadChatHistory(); }, { signal });
        host.addEventListener("nim-chat-newer", () => { void loadNewerHistory(); }, { signal });

        function setChatError(text) {
            clearTimeout(chatErrorTimer);
            chatError.classList.remove("is-fading");
            chatError.textContent = text;
            if (!text) return;
            chatErrorTimer = setTimeout(() => {
                chatError.classList.add("is-fading");
                chatErrorTimer = setTimeout(() => {
                    chatError.textContent = "";
                }, 300);
            }, 2200);
        }

        function updateLocation() {
            const active = window.nimContext.active;
            const enabled = window.nimContext.enabled;
            chatLocation.setAttribute("aria-pressed", String(active));
            chatLocation.setAttribute("aria-label", enabled ? "Disable location" : "Enable location");
            chatLocation.title = enabled ? active ? "Disable location" : "Waiting for location" : "Enable location";
            chatLocation.classList.toggle("is-active", active);
            const error = window.nimContext.takeError();
            if (error) setChatError(error);
        }

        chatLocation.addEventListener("click", () => window.nimContext.toggle(), { signal });
        window.nimContext.events.addEventListener("change", updateLocation, { signal });
        updateLocation();

        function formatElapsed(startedAt) {
            const seconds = Math.max(1, Math.floor((Date.now() - startedAt) / 1000));
            return seconds < 60 ? `${seconds}s` : `${Math.floor(seconds / 60)}m ${seconds % 60}s`;
        }

        function setAwaitingResponse(value, discard = false) {
            if (awaitingResponse === value) return;
            awaitingResponse = value;
            orbScene.dataset.reasoning = String(value);
            reasoningOverlay.style.opacity = value ? "1" : "0";
            if (value) {
                pendingMessageEvents = [];
                activity = { active: true, elapsed: "", startedAt: Date.now(), updates: [] };
                activityTimer = setInterval(() => {
                    activity.elapsed = formatElapsed(activity.startedAt);
                    host.querySelector("nim-chat-transcript")?.updateActivity(activity);
                }, 1000);
            } else {
                clearInterval(activityTimer);
                activityTimer = undefined;
                if (discard) activity = undefined;
                else if (activity) {
                    activity.active = false;
                    activity.elapsed = formatElapsed(activity.startedAt);
                }
            }
            renderAttachments();
            renderChatTranscript();
        }

        function isChatOpen() {
            const state = Alpine.$data(orbScene);
            return state.hud === "panel" && state.showChatForm;
        }

        function openAction(isChat, title) {
            actionPanel.classList.toggle("chat-panel", isChat);
            renderChatTranscript();
            if (isChat) {
                restoreDrawer();
                Alpine.nextTick(() => {
                    let attempts = 0;
                    const focus = () => {
                        if (!isChatOpen() || attempts++ >= 60) return;
                        const input = chatInput.hidden ? chatEditor.view.dom : chatInput;
                        if (chatForm.hidden || actionPanel.inert || getComputedStyle(input).visibility !== "visible") {
                            requestAnimationFrame(focus);
                        } else {
                            input.focus({ preventScroll: true });
                        }
                    };
                    requestAnimationFrame(focus);
                });
                void loadChatHistory();
            }
        }

        function mergeMessageTask(messageId, task, target = messageTasks) {
            if (typeof messageId !== "string" || typeof task?.id !== "string" || typeof task.updated_at !== "string") return false;

            if (!target.has(messageId)) target.set(messageId, new Map());

            const tasks = target.get(messageId);
            const previous = tasks.get(task.id);

            if (previous) {
                let startChanged = false;
                if (task.started_at && (!previous.started_at || task.started_at < previous.started_at)) {
                    previous.started_at = task.started_at;
                    startChanged = true;
                }

                const previousTime = Date.parse(previous.updated_at);
                const taskTime = Date.parse(task.updated_at);
                const previousFraction = (previous.updated_at.match(/\.(\d+)/)?.[1] || "").padEnd(9, "0");
                const taskFraction = (task.updated_at.match(/\.(\d+)/)?.[1] || "").padEnd(9, "0");

                if (previousTime > taskTime || previousTime === taskTime && previousFraction > taskFraction) return startChanged;

                if (previousTime === taskTime && previousFraction === taskFraction) {
                    if (!task.external_id || previous.external_id) return startChanged;
                    task = { ...previous, external_id: task.external_id };
                }
            }

            if (previous?.created_at && task.created_at && previous.created_at < task.created_at) task = { ...task, created_at: previous.created_at };
            if (previous?.external_id && !task.external_id) task = { ...task, external_id: previous.external_id };
            if (previous?.started_at && !task.started_at) task = { ...task, started_at: previous.started_at };

            tasks.set(task.id, task);
            return true;
        }

        function mergeToolEvent(event, messageId, target = messageTasks) {
            const value = event?.content?.json;
            const call = value?.call;
            if (value?.chat_id !== chatId || !(value.task_id || value.response_id) || !call?.id || !call?.name) return false;

            const status = event.name.endsWith(".completed") ? "complete" : event.name.endsWith(".failed") ? "error" : "started";
            const output = value.output === null || value.output === undefined ? null : typeof value.output === "string"
                ? { type: "text", text: value.output } : Array.isArray(value.output)
                    ? value.output : { type: "json", json: value.output };
            return mergeMessageTask(messageId || activeResponseId || value.response_id || value.task_id, {
                id: `${event.task_id}:${call.id}`, external_id: call.id, name: `tool.${call.name}`,
                status, output, reason: value.reason, call, created_at: event.created_at, updated_at: event.created_at,
                ...(status === "started" ? { started_at: event.created_at } : { ended_at: event.created_at }),
            }, target);
        }

        async function loadResponseStatus(id) {
            if (responseStatusLoads.has(id) || responseStatuses.has(id)) return;
            const message = chatMessages.get(id);
            if (!message || !message.reply_to_id) return;
            if (Array.isArray(message.tasks)) {
                const task = [...message.tasks].reverse().find((item) => item.name === "nim.message.response");
                responseStatuses.set(id, task?.id || null);
                if (task?.status === "error" && activeTaskId !== task.id
                    && !(awaitingResponse && activity?.messageId === message.reply_to_id)) {
                    responseFailures.set(id, { requestId: message.reply_to_id, responseId: id,
                        reason: task.reason || "Unable to generate a response.", retrying: false });
                    renderChatTranscript();
                }
                return;
            }
            const controller = new AbortController();
            responseStatusLoads.set(id, controller);
            signal.addEventListener("abort", () => controller.abort(), { once: true, signal: controller.signal });
            try {
                let cursor;
                let task;
                do {
                    const query = new URLSearchParams({ limit: "25", direction: "desc" });
                    if (cursor) query.set("cursor", cursor);
                    const result = await window.nimContext.fetch(`/chats/${encodeURIComponent(chatId)}/messages/${encodeURIComponent(id)}/tasks?${query}`, { signal: controller.signal });
                    if (!result.ok) throw new Error("Unable to load response status.");
                    const page = await result.json();
                    task = page.data.find((item) => item.name === "nim.message.response");
                    cursor = !task && page.next && page.data.length ? window.nimCursor(page.data.at(-1)) : undefined;
                } while (cursor);
                if (controller.signal.aborted || !chatMessages.has(id)) return;
                responseStatuses.set(id, task?.id || null);
                if (task?.status === "error" && activeTaskId !== task.id
                    && !(awaitingResponse && activity?.messageId === message.reply_to_id)) {
                    responseFailures.set(id, { requestId: message.reply_to_id, responseId: id,
                        reason: task.reason || "Unable to generate a response.", retrying: false });
                    renderChatTranscript();
                }
            } catch {
                if (!controller.signal.aborted) setChatError("Unable to load response status.");
            } finally {
                if (responseStatusLoads.get(id) === controller) responseStatusLoads.delete(id);
            }
        }

        host.addEventListener("nim-response-visible", (event) => {
            void loadResponseStatus(event.detail.id);
        }, { signal });

        function mergeMessageActivity(message) {
            if (message.content?.role !== "agent" || message.content?.tool_calls?.length || !Array.isArray(message.tasks)) return false;
            const key = message.reply_to_id || message.id;
            const stored = new Map();

            for (const task of message.tasks) {
                for (const event of Array.isArray(task.events) ? task.events : []) {
                    if (event.type === "event" && event.name?.startsWith("nim.message.response.tool.") && event.content) {
                        mergeToolEvent({ ...event, task_id: task.id }, message.id, stored);
                    }
                }
            }

            const entries = stored.get(message.id);
            if (entries) historicalTasks.set(message.id, entries);
            else historicalTasks.delete(message.id);
            activityStates.set(key, entries?.size ? "ready" : "empty");
            return true;
        }

        for (const message of chatMessages.values()) mergeMessageActivity(message);

        function mergeChatMessage(message, annotationsComplete = false) {
            if (!chatId || message?.chat_id !== chatId || typeof message.id !== "string"
                || typeof message.created_at !== "string" || !Number.isInteger(message.version)) {
                return false;
            }

            const activityChanged = mergeMessageActivity(message);

            const previous = chatMessages.get(message.id);
            if (previous && previous.version >= message.version) {
                let updated = previous;
                if (annotationsComplete && previous.version === message.version && message.content?.role === "agent"
                    && Array.isArray(message.annotations) && JSON.stringify(previous.annotations) !== JSON.stringify(message.annotations)) {
                    updated = { ...updated, annotations: message.annotations };
                }
                if (updated !== previous) {
                    chatMessages.set(message.id, updated);
                    return true;
                }

                return activityChanged;
            }

            chatMessages.set(message.id, message);
            return true;
        }

        function compareMessages(a, b) {
            const key = (message) => `${message.created_at.replace(/(?:\.(\d+))?Z$/, (_, fraction = "") => `.${fraction.padEnd(9, "0")}Z`)} ${message.id}`;
            return key(a).localeCompare(key(b));
        }

        function renderStreamingTranscript(bodyOnly = false) {
            const stream = activeTaskId && streamingResponses.get(activeTaskId);
            const transcript = host.querySelector("nim-chat-transcript");

            if (bodyOnly && stream?.responseId && chatMessages.get(stream.responseId)?.content?.content) return;

            if (!stream || stream.invalid || !stream.responseId || !transcript
                || chatMessages.get(stream.responseId)?.content?.content) {
                renderChatTranscript();
                return;
            }

            const rounds = [...stream.rounds.entries()].sort(([a], [b]) => a - b).map(([number, round]) => ({ ...round, number }));
            const content = [];
            let tool = null;

            for (const round of rounds) {
                if (round.thinking) content.push({ type: "thinking", thinking: round.thinking });
                if (round.tool !== null && round.tool !== undefined) tool = round.tool;
                if (round.text) content.push({ type: "text", text: round.text });
            }

            const message = { id: stream.responseId, reply_to_id: stream.requestId, stream_tool: tool, stream_rounds: rounds,
                content: { role: "agent", content } };

            if (bodyOnly && transcript.updateStreamingBody(message)) return;

            const tasks = [...(messageTasks.get(message.id)?.values() || [])].filter((task) => task.name?.startsWith("tool."))
                .sort((a, b) => a.created_at.localeCompare(b.created_at) || a.id.localeCompare(b.id));
            const steps = [...chatMessages.values()].filter((item) => item.reply_to_id === stream.requestId
                && (item.content?.role === "tool" || item.content?.tool_calls?.length)).sort(compareMessages).map((item) => item.content);

            if (!transcript.updateStreaming(message, tasks, steps, activity)) {
                renderChatTranscript();
                return;
            }
        }

        function renderChatTranscript() {
            const reserved = new Set([...(awaitingResponse ? [activity?.messageId, activeResponseId] : []),
                ...[...streamingResponses.values()].flatMap((stream) => [stream.requestId, stream.responseId])]);
            const ordered = [...chatMessages.values()].sort(compareMessages);
            if (historyDirection === "older") ordered.reverse();
            while (chatMessages.size + streamingResponses.size > 100) {
                const victim = ordered.shift();
                if (!victim) break;
                if (reserved.has(victim.id)) continue;
                chatMessages.delete(victim.id);
                host.querySelector("nim-chat-transcript")?.forgetMessage(victim.id, [...(messageTasks.get(victim.id)?.keys() || [])]);
                messageTasks.delete(victim.id);
                historicalTasks.delete(victim.id);
                responseStatusLoads.get(victim.id)?.abort();
                responseStatusLoads.delete(victim.id);
                responseStatuses.delete(victim.id);
                responseFailures.delete(victim.id);
                const activityKey = victim.reply_to_id || victim.id;
                activityLoads.get(activityKey)?.abort();
                activityLoads.delete(activityKey);
                activityStates.delete(activityKey);
                if (historyDirection === "older") historyNewer = true;
                else historyOlder = true;
            }

            const transcript = host.querySelector("nim-chat-transcript");
            const messages = new Map(chatMessages);

            for (const [id, stream] of streamingResponses) {
                if (stream.invalid) continue;
                const responseId = stream.responseId || id;
                const message = chatMessages.get(responseId) || { id: responseId, chat_id: chatId, reply_to_id: stream.requestId, created_at: stream.createdAt,
                    version: 0, content: { role: "agent", content: null }, artifacts: [] };
                const content = [];
                let tool = null;
                const rounds = [];

                for (const [number, round] of [...stream.rounds.entries()].sort(([a], [b]) => a - b)) {
                    if (round.thinking) content.push({ type: "thinking", thinking: round.thinking });
                    if (round.tool !== null && round.tool !== undefined) tool = round.tool;
                    if (round.text) content.push({ type: "text", text: round.text });
                    rounds.push({ ...round, number });
                }

                if (content.length || tool !== null || rounds.some((round) => round.calls?.length)) stream.visible = true;
                if (stream.visible) {
                    const saved = message.content?.content;
                    const retained = saved ? typeof saved === "string" ? [{ type: "text", text: saved }] : saved : content;
                    messages.set(responseId, { ...message, stream_tool: tool, stream_rounds: rounds,
                        content: { ...message.content, content: retained } });
                }
            }

            const hasArtifacts = [...chatMessages.values()]
                .some((message) => transcript.messageArtifacts(message.artifacts).length);
            if (hasArtifacts && !window.nimArtifact) {
                void loadArtifactView().then(renderChatTranscript).catch(() => {});
            }
            const tasks = new Map(messageTasks);
            for (const [id, stored] of historicalTasks) {
                tasks.set(id, new Map([...stored, ...(tasks.get(id) || [])]));
            }
            transcript.render({
                open: isChatOpen(), chatMessages: messages, messageTasks: tasks, activityStates, historyLoading, historyError, activity, sendWidgetMessage,
                responseFailures, retryResponse,
            });
        }

        function mergeChatPage(page) {
            let changed = false;
            for (const message of page.data) changed = mergeChatMessage(message) || changed;
            return changed;
        }

        async function loadChatHistory() {
            if (!chatId || historyLoading || !historyOlder) {
                return;
            }

            historyLoading = true;
            historyError = false;
            chatHistoryStatus.textContent = "Loading history…";

            try {
                const query = new URLSearchParams({ limit: historyLimit });
                const eligible = [...chatMessages.values()].filter((message) => (!awaitingResponse || message.id !== activity?.messageId))
                    .sort(compareMessages);
                if (eligible.length) query.set("cursor", window.nimCursor(eligible[0]));
                query.set("direction", "desc");
                const response = await window.nimContext.fetch(`/chats/${encodeURIComponent(chatId)}/messages?${query}`, { signal });
                if (!response.ok) throw new Error("Chat history request failed");
                const page = await response.json();
                if (signal.aborted) return;
                historyDirection = "older";
                mergeChatPage(page);
                historyCursor = page.next;
                historyOlder = !!page.next;

                if (awaitingResponse && activity?.messageId && [...chatMessages.values()].some((message) =>
                    message.reply_to_id === activity.messageId && message.content?.role === "agent"
                    && message.content?.content && !message.content?.tool_calls?.length)) {
                    setAwaitingResponse(false);
                }
            } catch {
                historyError = true;
            } finally {
                if (signal.aborted) return;
                historyLoading = false;
                renderChatTranscript();

                if (searchMessageId) {
                    const message = chatMessages.get(searchMessageId);

                    if (message) {
                        const id = searchMessageId;
                        searchMessageId = null;
                        window.history.replaceState({}, "", window.location.pathname);
                        requestAnimationFrame(() => {
                            const transcript = host.querySelector("nim-chat-transcript");
                            const row = [...host.querySelectorAll("#chat-messages > [data-row-key]")]
                                .find((item) => item.dataset.rowKey === `message:${id}`);

                            if (row) {
                                transcript.pinnedToBottom = false;
                                transcript.scrollToBottom = false;
                                row.scrollIntoView({ block: "center" });
                            } else {
                                void openMessageView(id, chatInput).catch(() => setChatError("Unable to open message."));
                            }
                        });
                    } else if (historyCursor && !historyError && !searchCursors.has(historyCursor)) {
                        searchCursors.add(historyCursor);
                        void loadChatHistory();
                    } else {
                        searchMessageId = null;
                        setChatError("Message not found.");
                    }
                }
            }
        }

        async function loadNewerHistory() {
            if (!chatId || historyLoading || !historyNewer) return;
            const eligible = [...chatMessages.values()].filter((message) => (!awaitingResponse || message.id !== activity?.messageId))
                .sort(compareMessages);
            if (!eligible.length) return;
            historyLoading = true;

            try {
                const query = new URLSearchParams({ limit: historyLimit, direction: "asc", cursor: window.nimCursor(eligible.at(-1)) });
                const response = await window.nimContext.fetch(`/chats/${encodeURIComponent(chatId)}/messages?${query}`, { signal });
                if (!response.ok) throw new Error("Chat history request failed");
                const page = await response.json();
                if (signal.aborted) return;
                historyDirection = "newer";
                mergeChatPage(page);
                historyNewer = !!page.next;
                historyError = false;
            } catch {
                historyError = true;
            } finally {
                if (!signal.aborted) {
                    historyLoading = false;
                    renderChatTranscript();
                    if (historyNewer && !historyError) requestAnimationFrame(() => {
                        const scroll = host.querySelector(".chat-scroll");
                        if (!signal.aborted && scroll && scroll.scrollHeight - scroll.clientHeight - scroll.scrollTop < 16) {
                            void loadNewerHistory();
                        }
                    });
                }
            }
        }

        async function refreshActivityHistory() {
            if (!chatId) return;

            try {
                const query = new URLSearchParams({ limit: historyLimit });
                const response = await window.nimContext.fetch(`/chats/${encodeURIComponent(chatId)}/messages?${query}`, { signal });
                if (!response.ok) return;
                const page = await response.json();
                if (signal.aborted) return;
                const changed = mergeChatPage(page);

                if (changed) renderChatTranscript();
            } catch {}
        }

        socket.binaryType = "arraybuffer";
        socket.addEventListener("open", () => {
            if (needsRecovery) {
                needsRecovery = false;
                void recoverResponse();
            }

            void loadChatHistory();
        }, { signal });
        socket.addEventListener("close", () => {
            activeRecovery?.abort();
            activeRecovery = undefined;
            recoveredTasks.clear();
            recovering = true;
            needsRecovery = true;
            streamingResponses.clear();
            renderChatTranscript();
            pendingArtifactEvents.clear();
            for (const attachment of pendingAttachments) {
                if (attachment.status === "uploading" || attachment.status === "evaluating") {
                    attachment.attempt++;
                    attachment.controller?.abort();
                    attachment.status = "error";
                    attachment.error = "Connection lost. Retry this attachment.";
                }
            }
            renderAttachments();
        }, { signal });
        socket.addEventListener("message", async (event) => {
            try {
                const payload = typeof event.data === "string" ? event.data : signalDecoder.decode(event.data);
                const signal = JSON.parse(payload);

                if (recovering && signal?.subject?.startsWith("nim.message.response.")) {
                    recoverySignals.push(signal);
                    return;
                }

                if (signal?.subject?.startsWith("nim.artifact.")) {
                    handleArtifactEvent(signal);
                    return;
                }

                if (signal?.subject?.startsWith("nim.message.task.")) {
                    const [messageId, task] = signal.content || [];

                    if (chatMessages.has(messageId) && mergeMessageTask(messageId, task)) renderChatTranscript();

                    return;
                }

                if (signal?.subject?.startsWith("nim.message.response.tool.")) {
                    const value = signal.content?.content?.json;
                    if (value?.task_id && (completedResponses.has(value.task_id) || activeTaskId && value.task_id !== activeTaskId)) return;
                    if (mergeToolEvent(signal.content)) renderChatTranscript();
                    return;
                }

                if (awaitingResponse && !activity?.messageId
                    && (signal?.subject?.startsWith("nim.message.response.")
                        || ["nim.message.created", "nim.message.interpretation.completed"].includes(signal?.subject)
                            && signal.content?.content?.role === "agent")) {
                    pendingMessageEvents.push(signal);
                    return;
                }

                handleMessageEvent(signal, true);
            } catch {
                return;
            }
        }, { signal });

        async function recoverResponse(requestId, responseId) {
            activeRecovery?.abort();
            const controller = new AbortController();
            activeRecovery = controller;
            const recoverySignal = controller.signal;
            signal.addEventListener("abort", () => controller.abort(), { once: true, signal: recoverySignal });
            try {
                const latest = requestId ? chatMessages.get(requestId)
                    : [...chatMessages.values()].filter((item) => item.content?.role === "user").sort(compareMessages).at(-1);
                const response = responseId ? chatMessages.get(responseId)
                    : [...chatMessages.values()].filter((item) => item.content?.role === "agent"
                        && item.reply_to_id === latest?.id && !item.content?.tool_calls?.length).sort(compareMessages).at(-1);
                if (!latest || !response) return;
                const base = `/chats/${encodeURIComponent(chatId)}/messages/${encodeURIComponent(response.id)}/tasks`;
                let task = Array.isArray(response.tasks) ? response.tasks.filter((item) => item.name === "nim.message.response").at(-1) : null;
                if (!Array.isArray(response.tasks) || activeTaskId && task?.id !== activeTaskId) {
                    let taskCursor;
                    do {
                        const query = new URLSearchParams({ limit: "25", direction: "desc" });
                        if (taskCursor) query.set("cursor", taskCursor);
                        const result = await window.nimContext.fetch(`${base}?${query}`, { signal: recoverySignal });
                        if (!result.ok) throw new Error("Unable to restore response activity.");
                        const page = await result.json();
                        if (recoverySignal.aborted) return;
                        task = page.data.find((item) => item.name === "nim.message.response");
                        taskCursor = !task && page.next && page.data.length ? window.nimCursor(page.data.at(-1)) : undefined;
                    } while (taskCursor);
                }
                if (!task) return;
                if (task.status === "error") {
                    streamingResponses.delete(task.id);
                    activeTaskId = undefined;
                    activeResponseId = undefined;
                    setAwaitingResponse(false, true);
                    responseFailures.set(response.id, { requestId: latest.id, responseId: response.id, reason: task.reason || "Unable to generate a response.", retrying: false });
                    renderChatTranscript();
                    return;
                }
                if (task.status === "complete") {
                    streamingResponses.delete(task.id);
                    completedResponses.add(task.id);
                    activeTaskId = undefined;
                    activeResponseId = undefined;
                    responseFailures.delete(response.id);
                    setAwaitingResponse(false);
                    await refreshActivityHistory();
                    renderChatTranscript();
                    return;
                }
                if (task.status !== "started" && task.status !== "pending") return;
                activeResponseId = response.id;
                activeTaskId = task.id;
                recoveredTasks.add(task.id);
                setAwaitingResponse(true);
                activity.messageId = latest.id;
                activity.startedAt = Date.parse(task.started_at) || Date.now();
                renderChatTranscript();
                const root = `/tasks/${encodeURIComponent(task.id)}/events`;
                const groups = [];
                let groupCursor;
                do {
                    const query = new URLSearchParams({ limit: "100", direction: "asc" });
                    if (groupCursor) query.set("cursor", groupCursor);
                    const groupsResponse = await window.nimContext.fetch(`${root}?${query}`, { signal: recoverySignal });
                    if (!groupsResponse.ok) throw new Error("Unable to restore response activity.");
                    const page = await groupsResponse.json();
                    groups.push(...page.data);
                    const last = page.data.at(-1);
                    groupCursor = page.next && last ? window.nimCursor({ id: last.type === "group" ? last.first_id : last.id,
                        created_at: last.created_at }) : undefined;
                } while (groupCursor);
                for (const group of groups) {
                    const first = group.type === "event" ? group.id : group.first_id;
                    const last = group.type === "event" ? group.id : group.last_id;
                    let cursor;
                    do {
                        const query = new URLSearchParams({ limit: "50", direction: "asc" });
                        if (cursor) query.set("cursor", cursor);
                        const result = await window.nimContext.fetch(`${root}/${encodeURIComponent(first)}/${encodeURIComponent(last)}?${query}`, { signal: recoverySignal });
                        if (!result.ok) throw new Error("Unable to restore response activity.");
                        const page = await result.json();
                        if (recoverySignal.aborted) return;
                        for (const event of page.data) {
                            replayedEvents.add(event.id);
                            if (event.name.startsWith("nim.message.response.tool.")) mergeToolEvent(event);
                            else handleMessageEvent({ subject: event.name, content: event });
                        }
                        cursor = page.next && page.data.length ? window.nimCursor(page.data.at(-1)) : undefined;
                    } while (cursor);
                }
                renderChatTranscript();
            } catch (error) {
                if (!recoverySignal.aborted) {
                    setAwaitingResponse(false, true);
                    setChatError(error.message || "Unable to restore response activity.");
                }
            } finally {
                if (activeRecovery !== controller) return;
                activeRecovery = undefined;
                recovering = false;
                if (recoverySignal.aborted) {
                    recoverySignals.length = 0;
                    replayedEvents.clear();
                    return;
                }
                for (const event of socket.activeResponses.values()) recoverySignals.unshift(event);
                for (const event of recoverySignals.splice(0)) {
                    if (replayedEvents.has(event.content?.id)) continue;
                    if (event.subject?.startsWith("nim.message.response.tool.")) {
                        if (mergeToolEvent(event.content)) renderChatTranscript();
                    } else handleMessageEvent(event, true);
                }
                replayedEvents.clear();
            }
        }

        void recoverResponse();

        function handleMessageEvent(signal, live = false) {
            const subject = signal?.subject;
            const payload = signal?.content?.content?.json ?? signal?.content;
            const message = subject === "nim.message.response.failed" ? payload?.request ?? payload : payload;
            const started = subject === "nim.message.response.started";
            const completed = subject === "nim.message.response.completed";

            if (live && message?.chat_id === chatId && message?.content?.role === "agent" && message.id) {
                if (subject === "nim.message.created" || completed) incomingResponses.add(message.id);

                if (incomingResponses.has(message.id) && ["nim.message.created", "nim.message.updated", "nim.message.interpretation.completed", "nim.message.response.completed"].includes(subject)) {
                    const emotions = [...new Set((message.annotations || [])
                        .filter((annotation) => annotation.type === "label" && ["angry", "sad", "happy"].includes(annotation.label))
                        .map((annotation) => annotation.label))];

                    if (emotions.length) orbScene.dataset.orbEmotion = emotions.join(",");
                }
            }

            if (started && message?.chat_id === chatId && message.request_id) {
                if (completedResponses.has(message.task_id)) return;
                if (!awaitingResponse) setAwaitingResponse(true);
                if (activity?.messageId && activity.messageId !== message.request_id) return;
                activity.messageId = message.request_id;
                activeTaskId = message.task_id;
                activeResponseId = message.response_id || activeResponseId;
                if (!recovering && message.response_id && chatMessages.has(message.response_id)
                    && !streamingResponses.has(message.task_id) && !recoveredTasks.has(message.task_id)) {
                    recoveredTasks.add(message.task_id);
                    recovering = true;
                    void recoverResponse(message.request_id, message.response_id);
                }
                renderChatTranscript();
            }

            if (["nim.message.interpretation.failed", "nim.message.response.failed"].includes(subject)
                && message?.chat_id === chatId && activity?.messageId === message?.id) {
                if (payload?.task_id && (completedResponses.has(payload.task_id) || activeTaskId && payload.task_id !== activeTaskId)) return;
                for (const [id, stream] of streamingResponses) {
                    if (stream.requestId === message.id) {
                        stream.status = "failed";
                        streamingResponses.delete(id);
                    }
                }
                if (payload?.task_id) {
                    completedResponses.add(payload.task_id);
                    messageTasks.delete(payload.task_id);
                }
                const responseId = activeResponseId || [...chatMessages.values()].filter((item) => item.reply_to_id === message.id
                    && item.content?.role === "agent" && !item.content?.tool_calls?.length).sort(compareMessages).at(-1)?.id;
                activeTaskId = undefined;
                activeResponseId = undefined;
                setAwaitingResponse(false, true);
                responseFailures.set(responseId || message.id, { requestId: message.id, responseId, reason: payload?.reason || "Unable to generate a response.", retrying: false });
                renderChatTranscript();
            }

            if (subject === "nim.message.response.delta" && message?.chat_id === chatId) {
                if (completedResponses.has(message.task_id)) return;
                if (activeTaskId && message.task_id !== activeTaskId) return;

                if (!awaitingResponse) {
                    setAwaitingResponse(true);
                    activity.messageId = message.request_id;
                }

                let stream = streamingResponses.get(message.task_id);

                if (!stream) {
                    stream = new ResponseStream(chatId, message.request_id, activeResponseId, message.task_id);
                    streamingResponses.set(message.task_id, stream);
                }

                const transition = stream.transition(message.sequence, message.round, message.event);
                if (transition === "ignored") return;

                if (message.resume && message.event?.type === "reset") {
                    for (const collection of [messageTasks, historicalTasks]) {
                        for (const tasks of collection.values()) {
                            for (const id of tasks.keys()) {
                                if (id.startsWith(`${message.task_id}:`)) tasks.delete(id);
                            }
                        }
                    }
                }
                if (transition === "gap") setChatError("Response updates are incomplete. Reload to restore activity.");
                if (transition === "gap" || transition === "immediate") {
                    renderChatTranscript();
                } else renderStreamingTranscript(transition === "body");
                return;
            }

            if (completed && message?.id && message.chat_id === chatId) {
                if (message.task_id && (completedResponses.has(message.task_id) || activeTaskId && message.task_id !== activeTaskId)) return;
                const stream = streamingResponses.get(message.task_id);
                if (stream) stream.status = "complete";
                streamingResponses.delete(message.task_id);
                if (message.task_id) completedResponses.add(message.task_id);
                activeTaskId = undefined;
                activeResponseId = undefined;
                responseFailures.delete(message.id);
            }

            const matchesActivity = completed && message?.chat_id === chatId
                && activity?.messageId && message?.reply_to_id === activity.messageId;
            const messageEvent = ["nim.message.created", "nim.message.updated", "nim.message.interpretation.completed",
                "nim.message.response.started", "nim.message.response.completed"].includes(subject);
            const changed = messageEvent && mergeChatMessage(message, subject === "nim.message.interpretation.completed");
            if (completed && message?.chat_id === chatId && message.task_id) {
                messageTasks.delete(message.task_id);
                messageTasks.delete(message.id);
            }

            if (matchesActivity) {
                if (awaitingResponse) setAwaitingResponse(false);
                else if (changed) renderChatTranscript();
                try { localStorage.setItem(`nim.activity.elapsed.${message.id}`, activity.elapsed); } catch {}
                updateActiveChatPreview(message);
                void loadChatList();
                void refreshActivityHistory();
            } else if (changed || completed && message?.chat_id === chatId) {
                renderChatTranscript();
            }
        }

        async function retryResponse(responseId) {
            const failure = responseFailures.get(responseId);
            if (awaitingResponse || !failure || !responseId) return;
            const { requestId } = failure;
            responseFailures.set(responseId, { ...failure, retrying: true });
            setAwaitingResponse(true);
            activity.messageId = requestId;
            renderChatTranscript();

            try {
                const response = await window.nimContext.fetch(`/chats/${encodeURIComponent(chatId)}/messages/${encodeURIComponent(responseId)}/retry`, { method: "POST", signal });
                if (!response.ok) throw new Error("Unable to retry this response.");
            } catch (error) {
                if (signal.aborted) return;
                setAwaitingResponse(false, true);
                responseFailures.set(responseId, { requestId, responseId, reason: error.message, retrying: false });
                renderChatTranscript();
            }
        }

        function handleArtifactEvent(event) {
            const id = event.content?.id;
            const status = event.subject === "nim.artifact.evaluation.completed" ? "ready"
                : ["nim.artifact.interpretation.failed", "nim.artifact.evaluation.failed"].includes(event.subject) ? "error" : null;
            if (!id || !status) return;

            const attachment = pendingAttachments.find((item) => item.artifactId === id && item.status === "evaluating");
            if (attachment) {
                attachment.status = status;
                if (status === "error") attachment.error = "Processing failed. Retry this attachment.";
                renderAttachments();
            } else if (pendingAttachments.some((item) => item.status === "uploading") && !pendingArtifactEvents.has(id)) {
                pendingArtifactEvents.set(id, event);
            }
        }

        function renderAttachments() {
            chatAttachments.hidden = pendingAttachments.length === 0;
            chatAttachmentDrawer.hidden = pendingAttachments.length === 0;
            chatSend.disabled = awaitingResponse || chatInput.readOnly || pendingAttachments.some((attachment) => attachment.status !== "ready");
            chatAttachments.replaceChildren(...pendingAttachments.map((attachment) => {
                const item = document.createElement("li");
                item.className = `attachment-tile is-${attachment.status}`;
                item.title = attachment.file.name;
                const thumbnail = document.createElement("div");
                thumbnail.className = "attachment-thumbnail";
                if (attachment.preview) {
                    const image = document.createElement("img");
                    image.src = attachment.preview;
                    image.alt = "";
                    thumbnail.append(image);
                } else {
                    const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                    const path = document.createElementNS("http://www.w3.org/2000/svg", "path");
                    icon.setAttribute("viewBox", "0 0 24 24");
                    icon.setAttribute("aria-hidden", "true");
                    path.setAttribute("d", attachmentPaths[attachment.kind]);
                    icon.append(path);
                    thumbnail.append(icon);
                }

                const status = document.createElement("span");
                status.className = "attachment-status";
                status.setAttribute("role", "status");
                status.textContent = attachment.status === "uploading" ? "Uploading"
                    : attachment.status === "evaluating" ? "Evaluating"
                    : attachment.status === "error" ? "Failed" : "Ready";
                if (attachment.status === "uploading" || attachment.status === "evaluating") {
                    const spinner = document.createElement("span");
                    spinner.className = "attachment-spinner";
                    spinner.setAttribute("aria-hidden", "true");
                    thumbnail.append(spinner);
                }
                if (attachment.status === "error") {
                    thumbnail.title = attachment.error;
                    const retry = document.createElement("button");
                    retry.type = "button";
                    retry.className = "attachment-retry";
                    const retryIcon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
                    const retryPath = document.createElementNS("http://www.w3.org/2000/svg", "path");
                    retryIcon.setAttribute("viewBox", "0 0 24 24");
                    retryIcon.setAttribute("aria-hidden", "true");
                    retryPath.setAttribute("d", "M20 7v5h-5 M20 12a8 8 0 1 0-2.3 5.7");
                    retryIcon.append(retryPath);
                    retry.append(retryIcon);
                    retry.setAttribute("aria-label", `Retry ${attachment.file.name}`);
                    retry.disabled = chatInput.readOnly;
                    retry.addEventListener("click", () => { void uploadAttachment(attachment); });
                    thumbnail.append(retry);
                }

                const name = document.createElement("span");
                name.className = "attachment-name";
                name.textContent = attachment.file.name;
                const remove = document.createElement("button");
                remove.type = "button";
                remove.className = "attachment-remove";
                remove.textContent = "×";
                remove.setAttribute("aria-label", `Remove ${attachment.file.name}`);
                remove.disabled = chatInput.readOnly;
                remove.addEventListener("click", () => {
                    if (chatInput.readOnly) return;
                    attachment.attempt++;
                    attachment.controller?.abort();
                    if (attachment.preview) URL.revokeObjectURL(attachment.preview);
                    pendingAttachments.splice(pendingAttachments.indexOf(attachment), 1);
                    if (!pendingAttachments.some((item) => item.status === "uploading")) pendingArtifactEvents.clear();
                    renderAttachments();
                    chatAttach.focus();
                });
                item.append(thumbnail, name, status, remove);
                return item;
            }));
        }

        function handleChatFiles(files) {
            if (chatInput.readOnly) return;
            const errors = [];
            for (const file of files) {
                const kind = file.type.startsWith("image/") ? "image"
                    : file.type.startsWith("audio/") ? "audio"
                    : file.type.startsWith("text/") || textExtensions.test(file.name) ? "text" : null;
                if (!kind) {
                    errors.push(`${file.name}: choose an audio, image, or text file.`);
                } else if (file.size > maxAttachmentSize) {
                    errors.push(`${file.name}: must be smaller than 10 MiB.`);
                } else {
                    const attachment = {
                        file, kind, artifactId: null, status: "uploading", attempt: 0,
                        preview: kind === "image" ? URL.createObjectURL(file) : null,
                    };
                    pendingAttachments.push(attachment);
                    void uploadAttachment(attachment);
                }
            }
            chatFiles.value = "";
            setChatError(errors.join(" "));
            renderAttachments();
        }

        async function uploadAttachment(attachment) {
            const attempt = ++attachment.attempt;
            attachment.artifactId = null;
            attachment.error = null;
            attachment.status = "uploading";
            attachment.controller = new AbortController();
            renderAttachments();

            try {
                if (!socket.connected) throw new Error("Connection unavailable. Retry this attachment.");
                if (attachment.url && /^https?:/i.test(attachment.url)) {
                    if (!attachment.resourceId) {
                        const response = await window.nimContext.fetch("/artifacts", {
                            method: "POST",
                            headers: { "Content-Type": "application/json" },
                            body: JSON.stringify({ name: attachment.file.name, url: attachment.url, media_type: "image/*" }),
                            signal: attachment.controller.signal,
                        });
                        if (!response.ok) throw new Error(`Image creation failed (${response.status}).`);
                        const artifact = await response.json();
                        if (!artifact?.id) throw new Error("Invalid upload response.");
                        attachment.resourceId = artifact.id;
                    }
                    const response = await window.nimContext.fetch(`/artifacts/${encodeURIComponent(attachment.resourceId)}/content`, {
                        signal: attachment.controller.signal,
                    });
                    if (!response.ok) throw new Error(`Image retrieval failed (${response.status}).`);
                    const blob = await response.blob();
                    if (!blob.type.startsWith("image/")) throw new Error("Clipboard URL did not return an image.");
                    if (!blob.size || blob.size > maxAttachmentSize) throw new Error("Image must be smaller than 10 MiB.");
                    if (attachment.attempt !== attempt || signal.aborted) return;
                    if (attachment.preview) URL.revokeObjectURL(attachment.preview);
                    attachment.preview = URL.createObjectURL(blob);
                    attachment.artifactId = attachment.resourceId;
                    attachment.status = "evaluating";
                    const event = pendingArtifactEvents.get(attachment.artifactId);
                    pendingArtifactEvents.delete(attachment.artifactId);
                    if (event) handleArtifactEvent(event);
                    return;
                }
                if (attachment.url && !attachment.file.size) {
                    const response = await fetch(attachment.url, { signal: attachment.controller.signal });
                    if (!response.ok) throw new Error(`Image retrieval failed (${response.status}).`);
                    const blob = await response.blob();
                    if (!blob.type.startsWith("image/")) throw new Error("Clipboard URL did not return an image.");
                    if (!blob.size || blob.size > maxAttachmentSize) throw new Error("Image must be smaller than 10 MiB.");
                    if (attachment.attempt !== attempt || signal.aborted) return;
                    const extensions = { "image/jpeg": "jpg", "image/png": "png", "image/gif": "gif", "image/webp": "webp", "image/avif": "avif", "image/svg+xml": "svg" };
                    const extension = extensions[blob.type.split(";")[0]] || "img";
                    attachment.file = new File([blob], `Pasted image.${extension}`, { type: blob.type });
                    attachment.preview = URL.createObjectURL(attachment.file);
                    renderAttachments();
                }
                const file = attachment.kind === "text" && !attachment.file.type.startsWith("text/")
                    ? new File([attachment.file], attachment.file.name, { type: "text/plain" })
                    : attachment.file;
                const body = new FormData();
                body.append("files", file);
                const response = await window.nimContext.fetch("/artifacts", { method: "POST", body, signal: attachment.controller.signal });
                if (!response.ok) {
                    const detail = (await response.text()).replace(/\s+/g, " ").trim().slice(0, 200);
                    throw new Error(detail || `Upload failed (${response.status}).`);
                }
                const artifacts = await response.json();
                if (!Array.isArray(artifacts) || artifacts.length !== 1 || typeof artifacts[0]?.id !== "string" || !artifacts[0].id) {
                    throw new Error("Invalid upload response.");
                }
                if (attachment.attempt !== attempt || signal.aborted) return;
                attachment.artifactId = artifacts[0].id;
                attachment.status = "evaluating";
                const event = pendingArtifactEvents.get(attachment.artifactId);
                pendingArtifactEvents.delete(attachment.artifactId);
                if (event) handleArtifactEvent(event);
            } catch (error) {
                if (attachment.attempt !== attempt || signal.aborted) return;
                attachment.status = "error";
                attachment.error = error.message || "Upload failed. Retry this attachment.";
            } finally {
                if (!pendingAttachments.some((item) => item.status === "uploading")) pendingArtifactEvents.clear();
                if (attachment.attempt === attempt && !signal.aborted) renderAttachments();
            }
        }

        function sendWidgetMessage(content, replyTo) {
            return submitChatMessage({ content, replyTo });
        }

        async function submitChatMessage(widget = null) {

            if (awaitingResponse || chatInput.readOnly) {
                if (widget) throw new Error("A message is already being sent.");
                return;
            }

            if (pendingAttachments.some((attachment) => attachment.status !== "ready")) {
                const error = "Wait for attachments to finish or retry or remove failed attachments.";
                setChatError(error);
                if (widget) throw new Error(error);
                return;
            }

            const state = window.Alpine.$data(orbScene);
            const text = widget ? widget.content : state.draft.trim();

            if (!widget && !text) {
                setChatError("Enter a message.");
                (chatInput.hidden ? chatEditor.view.dom : chatInput).focus();
                return;
            }

            setChatError("");
            const restoreFocus = document.activeElement === chatSend;
            chatInput.readOnly = true;
            chatEditor?.setEditable(false, false);
            if (chatFormatToggle) chatFormatToggle.disabled = true;
            chatSend.disabled = true;
            chatAttach.disabled = true;
            chatFiles.disabled = true;
            renderAttachments();

            try {
                const artifacts = widget ? [] : pendingAttachments.map(({ artifactId }) => artifactId);
                const path = chatId ? `/chats/${encodeURIComponent(chatId)}/messages` : "/chats/messages";
                setAwaitingResponse(true);
                const response = await window.nimContext.fetch(path, {
                    method: "POST",
                    headers: { "Content-Type": "application/json" },
                    body: JSON.stringify({ content: text, artifacts, ...(widget?.replyTo ? { reply_to_id: widget.replyTo } : {}) }),
                    signal,
                });

                if (!response.ok) {
                    throw new Error("Message submission failed");
                }

                const message = await response.json();
                if (signal.aborted) return;

                if (typeof message.chat_id !== "string" || !message.chat_id) {
                    throw new Error("Response is missing the chat ID");
                }

                const firstMessage = !chatId;
                chatId = message.chat_id;
                setActiveChat(chatId);
                if (!widget) {
                    chatEditor?.commands.clearContent();
                    state.draft = "";
                    requestAnimationFrame(resizeChatInput);
                    for (const attachment of pendingAttachments) {
                        if (attachment.preview) URL.revokeObjectURL(attachment.preview);
                    }
                    pendingAttachments.length = 0;
                }
                renderAttachments();
                mergeChatMessage(message);
                if (activity) activity.messageId = message.id;

                const pending = pendingMessageEvents;
                pendingMessageEvents = [];

                for (const event of pending) handleMessageEvent(event, true);

                host.querySelector("nim-chat-transcript").scrollToBottom = true;
                renderChatTranscript();

                if (firstMessage) {
                    window.history.replaceState({}, "", `/web/chat/${encodeURIComponent(chatId)}`);
                    void loadChatList();
                    void loadChatHistory();
                }
            } catch (error) {
                if (signal.aborted) return;
                setAwaitingResponse(false, true);
                setChatError(error.message?.startsWith("Upload") || error.message?.startsWith("Invalid upload")
                    ? error.message : "Send failed. Try again.");
                if (widget) throw error;
            } finally {
                if (signal.aborted) return;
                chatInput.readOnly = false;
                chatEditor?.setEditable(true, false);
                if (chatFormatToggle) chatFormatToggle.disabled = false;
                chatAttach.disabled = false;
                chatFiles.disabled = false;
                renderAttachments();

                if (restoreFocus && isChatOpen() && document.activeElement === document.body) {
                    (chatInput.hidden ? chatEditor.view.dom : chatInput).focus();
                }
            }
        }

        return {
            openAction, renderChatTranscript, submitChatMessage, handleChatFiles, setChatError,
            closeDrawer, dismissOverlayDrawer,
            hasMessage(id) { return chatMessages.has(id) || id === activity?.messageId; },
        };
    }

    connectedCallback() {
        const template = document.getElementById("chat-template");
        const content = template.content.cloneNode(true);
        const initial = template.content.querySelector(".action-view");
        if (initial) initial.dataset.chat = "null";
        customElements.upgrade(content);
        this.replaceChildren(content);
        this.listeners = new AbortController();
        this.controller = this.createView(this, this.listeners.signal);
    }

    disconnectedCallback() {
        this.listeners?.abort();
    }
});
