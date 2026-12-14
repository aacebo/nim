customElements.define("nim-memory-details", class extends HTMLElement {
    configure(selectionArt) {
        this.details = this.querySelector("#memory-details");
        this.titleElement = this.querySelector("#memory-detail-title");
        this.art = this.querySelector("#memory-detail-art");
        this.meta = this.querySelector("#memory-detail-meta");
        this.summary = this.querySelector("#memory-detail-summary");
        this.expand = this.querySelector("#memory-expand");
        this.artifacts = document.createElement("div");
        this.artifacts.id = "memory-detail-artifacts";
        this.artifacts.setAttribute("role", "region");
        this.artifacts.setAttribute("aria-label", "Memory artifacts");
        this.artifacts.tabIndex = 0;
        this.summary.after(this.artifacts);
        this.selectionArt = selectionArt;
        this.art.removeAttribute("aria-hidden");
    }

    show(memory, topology, expandable, dateFormat) {
        this.titleElement.textContent = memory.title;
        this.meta.replaceChildren(...[
            dateFormat.format(new Date(memory.date)),
            memory.type,
            `Record ${String(memory.index + 1).padStart(3, "0")}`,
        ].map((text) => {
            const row = document.createElement("span");
            row.textContent = text;
            return row;
        }));
        this.summary.innerHTML = renderSummaryMarkdown(memory.summary);
        this.details.dataset.topology = topology;
        this.details.hidden = false;
        this.expand.hidden = !expandable;
        this.renderMemoryArtifacts(memory);
    }

    renderMemoryArtifacts(memory) {
        const detailArtifacts = this.artifacts;
        const selectionArt = this.selectionArt;
        const detailArt = this.art;
        const artifacts = memory.record.artifacts ?? [];
        if (!artifacts.length) {
            detailArtifacts.replaceChildren();
            detailArtifacts.hidden = true;
            delete detailArtifacts.dataset.key;
            selectionArt.replaceChildren();
            selectionArt.hidden = true;
            detailArt.replaceChildren();
            detailArt.hidden = true;
            return;
        }
        const image = artifacts.find(window.nimArtifact.isImage);
        const key = `${memory.id}:${artifacts.map((item) => `${item.id}:${item.version}`).join(",")}`;
        if (detailArtifacts.dataset.key === key) return;
        detailArtifacts.dataset.key = key;
        detailArtifacts.hidden = artifacts.length === 0;
        detailArtifacts.replaceChildren(window.nimArtifact.list(artifacts));
        detailArtifacts.scrollTop = 0;
        selectionArt.replaceChildren();
        detailArt.replaceChildren();
        selectionArt.hidden = !image;
        detailArt.hidden = !image;
        if (image) {
            selectionArt.append(window.nimArtifact.image(image));
            const button = document.createElement("button");
            button.type = "button";
            button.className = "memory-image-open";
            button.setAttribute("aria-label", `View ${image.name || "memory image"}`);
            button.append(window.nimArtifact.image(image));
            button.onclick = () => { void openArtifactView(image.id, button); };
            detailArt.append(button);
        }
    }
});
