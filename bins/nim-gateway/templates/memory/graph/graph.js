customElements.define("nim-memory-graph", class extends HTMLElement {
    makeSvgElement(tag, attributes) {
        const element = document.createElementNS("http://www.w3.org/2000/svg", tag);

        for (const [name, value] of Object.entries(attributes)) {
            element.setAttribute(name, value);
        }

        return element;
    }

    disconnectedCallback() {
        this.stop();
    }

    stop() {
        cancelAnimationFrame(this.frame);
    }

    positionGraphEdge(line, joint, from, to) {
        const x1 = from.x + from.dx;
        const y1 = from.y + from.dy;
        const x2 = to.x + to.dx;
        const y2 = to.y + to.dy;
        line.setAttribute("x1", x1);
        line.setAttribute("y1", y1);
        line.setAttribute("x2", x2);
        line.setAttribute("y2", y2);
        joint.setAttribute("transform", `translate(${(x1 + x2) / 2} ${(y1 + y2) / 2}) rotate(45)`);
    }

    moveNodes(graphNodes, graphEdges, highlightedId, reducedMotion, positionDetails) {
        cancelAnimationFrame(this.frame);
        const anchor = graphNodes.get(highlightedId);

        for (const { line, fromId, toId } of graphEdges.values()) {
            line.classList.toggle("memory-link-highlight", fromId === highlightedId || toId === highlightedId);
        }

        const moves = [...graphNodes.values()].map((node) => {
            let x = 0;
            let y = 0;

            if (anchor && anchor !== node) {
                const dx = node.x - anchor.x;
                const dy = node.y - anchor.y;
                const distance = Math.hypot(dx, dy);
                const push = Math.max(0, 38 * (1 - distance / 410));
                x = dx / distance * push;
                y = dy / distance * push;
            }

            return { node, x, y, dx: node.dx, dy: node.dy, scale: node.scale, targetScale: anchor === node ? 1.55 : 1 };
        }).filter((move) => move.x !== move.dx || move.y !== move.dy || move.scale !== move.targetScale);
        const movingNodes = new Set(moves.map(({ node }) => node));
        const movingEdges = [...graphEdges.values()].filter(({ from, to }) => movingNodes.has(from) || movingNodes.has(to));
        const start = performance.now();

        const draw = (now) => {
            const progress = reducedMotion.matches || this.querySelector("#memory-graph").hidden ? 1 : Math.min(1, (now - start) / 180);
            const ease = 1 - (1 - progress) ** 3;

            for (const move of moves) {
                const { node } = move;
                node.dx = move.dx + (move.x - move.dx) * ease;
                node.dy = move.dy + (move.y - move.dy) * ease;
                node.scale = move.scale + (move.targetScale - move.scale) * ease;
                node.button.style.transform = `translate(${node.dx}px, ${node.dy}px) scale(${node.scale})`;
                node.button.style.zIndex = anchor === node ? "1" : "";
            }

            for (const { line, joint, from, to } of movingEdges) {
                this.positionGraphEdge(line, joint, from, to);
            }

            positionDetails();

            if (progress < 1 && moves.length) {
                this.frame = requestAnimationFrame(draw);
            }
        };

        draw(start);
    }
});