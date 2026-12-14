customElements.define("nim-memory-timeline", class extends HTMLElement {
    timelinePoint(progress, width, height) {
        const wave = Math.sin(progress * Math.PI * 4.2);
        return { x: (progress - 0.5) * width, y: height * (0.59 + wave * 0.035) - height / 2, z: 0 };
    }

    projectTimeline({ x, y, z }, width, height) {
        const scale = width / (width + z);
        return { x: width / 2 + x * scale, y: height / 2 + y * scale };
    }

    timelineSlice(progress, width, height, time, lift) {
        const point = this.timelinePoint(progress, width, height);
        const next = this.timelinePoint(progress + 0.001, width, height);
        const dx = next.x - point.x;
        const dy = next.y - point.y;
        const dz = next.z - point.z;
        const length = Math.hypot(dx, dy, dz);
        const planar = Math.hypot(dx, dy);
        const nx = -dy / planar;
        const ny = dx / planar;
        const radius = Math.min(width * 0.10, height * 0.14) * (1 + lift * 0.22);
        const twist = progress * 7.1 + time * 0.21;
        const corners = [];

        for (let side = 0; side < 6; side++) {
            const angle = side * Math.PI / 3 + twist;
            const a = Math.cos(angle) * radius;
            const b = Math.sin(angle) * radius * 0.76;
            corners.push(this.projectTimeline({
                x: point.x + nx * a - dz * ny / length * b - nx * lift * 23,
                y: point.y + ny * a + dz * nx / length * b - ny * lift * 23,
                z: point.z + planar / length * b - lift * width * 0.035,
            }, width, height));
        }

        return corners;
    }

    traceTimeline(timelineContext, points) {
        timelineContext.moveTo(points[0].x, points[0].y);

        for (let index = 1; index < points.length; index++) {
            timelineContext.lineTo(points[index].x, points[index].y);
        }
    }

    draw({ timelineWidth, timelineHeight, timelineHover, timelineContext, timelineSliceCount, theme, visibleMarkers, host,
        still, elapsed, timelineLift, timelineLiftAt }) {
        const width = timelineWidth;
        const height = timelineHeight;
        const time = still ? 0 : elapsed;
        const reveal = still ? 1 : Math.min(1, elapsed / 1.08);
        const limit = reveal * reveal * (3 - 2 * reveal);

        if (timelineHover) {
            timelineLiftAt = Number(timelineHover.dataset.progress);
        }

        timelineLift += ((timelineHover ? 1 : 0) - timelineLift) * (still ? 1 : 0.24);
        timelineContext.clearRect(0, 0, width, height);
        timelineContext.lineJoin = "round";

        const slices = [];

        for (let index = 0; index <= timelineSliceCount; index++) {
            const progress = index / timelineSliceCount;

            if (progress > limit) {
                break;
            }

            const lift = Math.max(0, 1 - Math.abs(progress - timelineLiftAt) / 0.024) * timelineLift;
            slices.push(this.timelineSlice(progress, width, height, time, lift));
        }

        const glow = timelineContext.createLinearGradient(0, 0, width, 0);
        glow.addColorStop(0, theme.cyan);
        glow.addColorStop(0.4, "#4672ff");
        glow.addColorStop(0.7, theme.violet);
        glow.addColorStop(1, theme.pink);
        timelineContext.strokeStyle = glow;
        timelineContext.lineWidth = 1;

        // A shallow flowing mesh, with no opaque cross-section fills.
        const ribbonPoint = (progress, lane) => {
            const center = this.projectTimeline(this.timelinePoint(progress, width, height), width, height);
            const phase = progress * Math.PI * 5 + time * 0.18;
            const amplitude = Math.min(height * 0.085, 44);
            return { x: center.x, y: center.y + Math.sin(phase + lane * 2.4) * amplitude + lane * amplitude * 0.45 };
        };
        for (let lane = 0; lane <= 20; lane++) {
            timelineContext.beginPath();
            this.traceTimeline(timelineContext, slices.map((_, index) => ribbonPoint(index / timelineSliceCount, lane / 10 - 1)));
            timelineContext.globalAlpha = 0.48;
            timelineContext.stroke();
        }
        for (let index = 0; index < slices.length; index += 2) {
            timelineContext.beginPath();
            this.traceTimeline(timelineContext, Array.from({ length: 21 }, (_, lane) => ribbonPoint(index / timelineSliceCount, lane / 10 - 1)));
            timelineContext.globalAlpha = 0.28;
            timelineContext.stroke();
        }
        // A brighter center ridge keeps the sinusoidal strand legible on dim or high-contrast displays.
        timelineContext.beginPath();
        this.traceTimeline(timelineContext, slices.map((_, index) => ribbonPoint(index / timelineSliceCount, 0)));
        timelineContext.globalAlpha = 0.82;
        timelineContext.lineWidth = 1.4;
        timelineContext.shadowColor = theme.cyan;
        timelineContext.shadowBlur = 5;
        timelineContext.stroke();
        timelineContext.shadowBlur = 0;
        timelineContext.globalAlpha = 1;
        for (const button of visibleMarkers) {
            const progress = Number(button.dataset.progress);
            if (progress > limit) continue;
            const anchor = this.projectTimeline(this.timelinePoint(progress, width, height), width, height);
            const active = button.getAttribute("aria-current") === "true";
            timelineContext.beginPath();
            timelineContext.arc(anchor.x, anchor.y, active ? 4.5 : 2.8, 0, Math.PI * 2);
            timelineContext.fillStyle = active ? theme.cyan : "#d9ddff";
            timelineContext.shadowColor = active ? theme.cyan : theme.violet;
            timelineContext.shadowBlur = active ? 14 : 7;
            timelineContext.fill();
            timelineContext.shadowBlur = 0;
            if (active) {
                timelineContext.beginPath();
                timelineContext.arc(anchor.x, anchor.y, 10, 0, Math.PI * 2);
                timelineContext.strokeStyle = theme.cyan;
                timelineContext.lineWidth = 0.8;
                timelineContext.stroke();
                const card = host.querySelector(".memory-selection");
                card.style.left = `${anchor.x}px`;
                card.style.top = `${anchor.y - 54}px`;
            }
        }
        return { slices, timelineLift, timelineLiftAt };
    }
});