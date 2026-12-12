window.createChatComposer = async ({ element, input, toggle, signal, submit, paste, resize }) => {
    const [{ Editor, InputRule, markInputRule, textblockTypeInputRule }, { default: StarterKit }, { Markdown },
        { default: Placeholder }, { default: Bold }, { default: Strike }, { default: Link }, { default: CodeBlock }] = await Promise.all([
        import("https://esm.sh/@tiptap/core@3.35.2"),
        import("https://esm.sh/@tiptap/starter-kit@3.35.2"),
        import("https://esm.sh/@tiptap/markdown@3.35.2?deps=marked@17.0.1"),
        import("https://esm.sh/@tiptap/extension-placeholder@3.35.2"),
        import("https://esm.sh/@tiptap/extension-bold@3.35.2"),
        import("https://esm.sh/@tiptap/extension-strike@3.35.2"),
        import("https://esm.sh/@tiptap/extension-link@3.35.2"),
        import("https://esm.sh/@tiptap/extension-code-block@3.35.2"),
    ]);

    if (signal.aborted) return null;

    const SlackBold = Bold.extend({
        addInputRules() {
            return [...this.parent(), markInputRule({ find: /(?:^|\s)(\*(?!\s|\*)((?:[^*]+))\*)$/, type: this.type })];
        },
    });
    const SlackStrike = Strike.extend({
        addInputRules() {
            return [...this.parent(), markInputRule({ find: /(?:^|\s)(~(?!\s|~)((?:[^~]+))~)$/, type: this.type })];
        },
    });
    const MarkdownLink = Link.extend({
        addInputRules() {
            return [new InputRule({
                find: /\[([^\]\n]+)\]\((https?:\/\/[^\s)]+)\)$/,
                handler: ({ state, range, match }) => {
                    state.tr.insertText(match[1], range.from, range.to);
                    state.tr.addMark(range.from, range.from + match[1].length, this.type.create({ href: match[2] }));
                },
            })];
        },
    });
    const SlackCodeBlock = CodeBlock.extend({
        addInputRules() {
            return [...this.parent(), textblockTypeInputRule({ find: /^```$/, type: this.type })];
        },
    });
    let editor;
    const sync = () => {
        const document = editor.getJSON();
        const source = JSON.stringify(document);
        const paths = [];
        const preservePaths = (node) => {
            if (typeof node.text === "string") {
                node.text = node.text.replace(/(^|[\s("'])((?:~\/|\/|[A-Za-z]:\\)[^\s<>"'`]*(?:[ \t]+(?=[^\s<>"'`]*(?:[/\\]|$))[^\s<>"'`]*)*)/gu,
                    (_match, prefix, path) => {
                        let marker = `NIMPATH${paths.length}END`;
                        while (source.includes(marker)) marker += "X";
                        paths.push({ marker, path });
                        return prefix + marker;
                    });
            }

            for (const child of node.content || []) preservePaths(child);
        };
        preservePaths(document);
        let markdown = editor.markdown.serialize(document);
        for (const { marker, path } of paths) markdown = markdown.replaceAll(marker, path);
        input.value = markdown;
        input.dispatchEvent(new Event("input", { bubbles: true }));
    };

    editor = new Editor({
        element,
        extensions: [StarterKit.configure({ bold: false, strike: false, link: false, codeBlock: false }), SlackBold, SlackStrike,
            MarkdownLink.configure({ openOnClick: false }), SlackCodeBlock, Markdown,
            Placeholder.configure({ placeholder: "Ask me anything…" })],
        content: input.value,
        contentType: "markdown",
        editorProps: {
            attributes: { role: "textbox", "aria-label": "Message", "aria-multiline": "true", spellcheck: "true" },
            handleKeyDown: (_view, event) => {
                if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === "f") {
                    event.preventDefault();
                    toggle.click();
                    return true;
                }

                if (event.isComposing || event.key !== "Enter" || event.shiftKey) return false;
                event.preventDefault();
                void submit();
                return true;
            },
            handlePaste: (_view, event) => paste(event),
        },
        onUpdate: sync,
    });

    toggle.addEventListener("click", () => {
        const raw = input.hidden;

        if (!raw) editor.commands.setContent(input.value, { contentType: "markdown", emitUpdate: false });
        input.hidden = !raw;
        element.hidden = raw;
        toggle.setAttribute("aria-pressed", String(raw));
        toggle.setAttribute("aria-label", raw ? "Show rendered Markdown" : "Show raw Markdown");
        toggle.title = raw ? "Show rendered Markdown" : "Show raw Markdown";
        toggle.textContent = raw ? "Aa" : "</>";

        if (raw) {
            resize();
            input.focus();
        } else {
            editor.commands.focus();
        }
    }, { signal });
    signal.addEventListener("abort", () => editor.destroy(), { once: true });

    return editor;
};
