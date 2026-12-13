customElements.define("nim-orb", class extends HTMLElement {
    connectedCallback() {
        if (!this.hasChildNodes()) {
            this.append(document.getElementById("orb-template").content.cloneNode(true));
        }
        this.cleanup = this.animateOrb(this.querySelector("#orb"), this.querySelector("#orb-trigger"));
    }

    disconnectedCallback() {
        this.cleanup?.();
        this.cleanup = undefined;
    }

    animateOrb(canvas, trigger) {
        const context = canvas.getContext("2d");
        if (!context) return;
        const scene = canvas.closest(".orb-scene");
        const listeners = new AbortController();
        const turn = 2 * Math.PI;
        const latitudeSteps = 38;
        const longitudeSteps = 72;
        const tilt = 0.34;
        const roll = -0.38;
        const tiltCos = Math.cos(tilt);
        const tiltSin = Math.sin(tilt);
        const rollCos = Math.cos(roll);
        const rollSin = Math.sin(roll);
        const gradientStops = [0, 0.34, 0.62, 0.86, 1];
        const colorStops = [0, 0.34, 0.5, 0.62, 0.86, 1];
        const emotionTransitionDuration = 1200;
        const palettes = [
            [[0, 231, 255], [70, 114, 255], [156, 87, 255], [240, 46, 255], [255, 88, 200]],
            [[103, 107, 255], [129, 121, 255], [189, 143, 255], [247, 105, 203], [255, 118, 155]],
            [[18, 245, 182], [48, 200, 227], [64, 139, 255], [127, 87, 255], [191, 104, 255]],
        ];
        const chatPalette = [[14, 49, 108], [14, 49, 108], [14, 49, 108], [14, 49, 108], [14, 49, 108]];
        const chatActivePalette = [[20, 81, 180], [20, 81, 180], [20, 81, 180], [20, 81, 180], [20, 81, 180]];
        const emotionPalettes = {
            angry: { base: [175, 35, 48], active: [245, 65, 75], sparkle: [255, 145, 135] },
            sad: { base: [90, 40, 140], active: [145, 75, 205], sparkle: [200, 155, 245] },
            happy: { base: [190, 100, 15], active: [255, 165, 30], sparkle: [255, 205, 125] },
        };
        const transitionDuration = 18;
        const rippleDuration = 1.5;
        const idleMotionRate = 3;
        const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
        const beads = Array.from({ length: 1200 }, (_, index) => ({
            latitude: Math.asin(2 * Math.random() - 1),
            longitude: Math.random() * turn,
            phase: Math.random() * turn,
            speed: 0.16 + Math.random() * 0.29,
            size: 0.65 + Math.random() * 0.8,
            distance: 1.05 + Math.random() * 0.16,
            halo: index % 3 === 0,
        }));
        const mesh = Array.from({ length: latitudeSteps + 1 }, (_, row) =>
            Array.from({ length: longitudeSteps }, (_, column) =>
                direction(Math.PI * (row / latitudeSteps - 0.5), turn * column / longitudeSteps),
            ),
        );
        const points = mesh.map((ring) => ring.map(() => ({ x: 0, y: 0, z: 0 })));
        const beadPoint = { x: 0, y: 0, z: 0 };
        let size;
        let radius;
        let color;
        let sparkleColor;
        let frame;
        let previous;
        let needsRefresh = false;
        let time = 0;
        let particleTime = 0;
        let activeTime = 0;
        let ripple;
        let rippleFront;
        let rippleStrength;
        let rippleGlow;
        let reasoning = false;
        let activity = 0;
        let displayedColors;
        let displayedSparkles;
        let loaderColor;
        let emotionFrom;
        let sparkleFrom;
        let emotionStarted;
        let lastEmotion = isChat() ? scene?.dataset.orbEmotion || "" : "";

        function isReasoning() {
            return scene?.dataset.reasoning === "true";
        }

        function isChat() {
            return scene?.classList.contains("is-chat") || document.documentElement.classList.contains("chat-route");
        }

        function direction(latitude, longitude) {
            const ring = Math.cos(latitude);
            const x = ring * Math.sin(longitude);
            const y = Math.sin(latitude);
            const z = ring * Math.cos(longitude);
            const tiltedY = y * tiltCos - z * tiltSin;

            return {
                x: x * rollCos - tiltedY * rollSin,
                y: x * rollSin + tiltedY * rollCos,
                z: y * tiltSin + z * tiltCos,
            };
        }

        function project(direction, point) {
            const { x, y, z } = direction;
            const swell = 1
                + 0.071 * Math.sin(5.2 * x + 3.8 * y + 2.4 * z + time * 0.44)
                + 0.049 * Math.sin(7.1 * y - 4.5 * x + 3.7 * z - time * 0.31)
                + 0.027 * Math.sin(11 * z + 3.6 * y + time * 0.38);
            const scale = radius * swell * (1 + 0.11 * z);

            point.x = x * scale;
            point.y = y * scale;
            point.z = z;
            applyRipple(point);
        }

        function applyRipple(point, amplitude = 1) {
            point.glow = 0;

            if (ripple) {
                const dx = point.x / radius - ripple.x;
                const dy = point.y / radius - ripple.y;
                const distance = Math.hypot(dx, dy);
                const wave = (distance - rippleFront) / 0.21;
                const band = Math.exp(-wave * wave);
                const displacement = amplitude * rippleStrength * Math.cos(wave * 1.7) * band;
                const scale = displacement / Math.max(distance, 0.09);

                point.x += dx * scale;
                point.y += dy * scale;
                point.glow = band;
            }
        }

        function startRipple(event) {
            if (reducedMotion.matches || document.hidden) {
                return;
            }

            const bounds = canvas.getBoundingClientRect();
            const pointer = event.detail > 0;
            ripple = {
                x: pointer ? (event.clientX - bounds.left - bounds.width / 2) / radius : 0,
                y: pointer ? (event.clientY - bounds.top - bounds.height / 2) / radius : 0,
                start: time,
            };
        }

        function gradient() {
            if (!Number.isFinite(radius) || radius <= 0) {
                return context.createLinearGradient(0, 0, 1, 1);
            }

            const emotions = (isChat() ? scene?.dataset.orbEmotion || "" : "").split(",").map((name) => emotionPalettes[name]).filter(Boolean);
            const paletteSet = isChat() ? [chatPalette] : palettes;
            const position = time / transitionDuration;
            const index = Math.floor(position);
            const progress = position - index;
            const blend = progress * progress * (3 - 2 * progress);
            const from = paletteSet[index % paletteSet.length];
            const to = paletteSet[(index + 1) % paletteSet.length];
            const transition = emotionFrom && !reducedMotion.matches ? Math.min(1, (performance.now() - emotionStarted) / emotionTransitionDuration) : 1;
            const eased = transition * transition * (3 - 2 * transition);
            const result = context.createLinearGradient(-radius * 0.83, -radius, radius * 0.65, radius);
            const sparkle = context.createLinearGradient(-radius * 0.83, -radius, radius * 0.65, radius);

            displayedColors = [];
            displayedSparkles = [];

            for (const [stopIndex, stop] of colorStops.entries()) {
                let channels;
                let highlights;

                if (emotions.length) {
                    const value = stop * (emotions.length - 1);
                    const left = Math.floor(value);
                    const right = Math.min(left + 1, emotions.length - 1);
                    const fraction = value - left;
                    const colors = emotions.map((emotion) => emotion.base.map((channel, i) => channel + (emotion.active[i] - channel) * activity));

                    channels = colors[left].map((channel, i) => channel + (colors[right][i] - channel) * fraction);
                    highlights = emotions.length === 1 ? emotions[0].sparkle : channels;
                } else {
                    const right = Math.max(1, gradientStops.findIndex((value) => value >= stop));
                    const left = right - 1;
                    const fraction = (stop - gradientStops[left]) / (gradientStops[right] - gradientStops[left]);

                    channels = from[left].map((channel, i) => {
                        const first = channel + (to[left][i] - channel) * blend;
                        const second = from[right][i] + (to[right][i] - from[right][i]) * blend;
                        const value = first + (second - first) * fraction;
                        return isChat() ? value + (chatActivePalette[left][i] - value) * activity : value;
                    });
                    highlights = isChat() ? [80 + 40 * activity, 140 + 60 * activity, 205 + 50 * activity] : channels;
                }

                if (transition < 1) {
                    channels = channels.map((channel, i) => emotionFrom[stopIndex][i] + (channel - emotionFrom[stopIndex][i]) * eased);
                    highlights = highlights.map((channel, i) => sparkleFrom[stopIndex][i] + (channel - sparkleFrom[stopIndex][i]) * eased);
                }

                displayedColors.push(channels);
                displayedSparkles.push(highlights);
                result.addColorStop(stop, `rgb(${channels.join(", ")})`);
                sparkle.addColorStop(stop, `rgb(${highlights.join(", ")})`);
            }

            if (transition >= 1) {
                emotionFrom = undefined;
                sparkleFrom = undefined;
            }

            if (scene && isChat()) {
                const midpoint = Math.floor(displayedColors.length / 2);
                const color = `rgb(${displayedColors[midpoint].map((value, index) =>
                    Math.round(value * 0.6 + displayedSparkles[midpoint][index] * 0.4)).join(" ")})`;

                if (color !== loaderColor) {
                    scene.style.setProperty("--orb-loader-color", color);
                    loaderColor = color;
                }
            }

            if (emotions.length && scene) {
                const inner = displayedColors[0].map((channel) => Math.round(channel * 0.5));
                const outer = displayedColors[displayedColors.length - 1].map((channel) => Math.round(channel * 0.18));
                const reasoning = displayedColors[Math.floor(displayedColors.length / 2)].map((channel) => Math.round(channel * 0.9));

                scene.style.setProperty("--orb-background-inner", `rgb(${inner.join(" ")})`);
                scene.style.setProperty("--orb-background-outer", `rgb(${outer.join(" ")})`);
                scene.style.setProperty("--orb-reasoning-color", `rgb(${reasoning.join(" ")} / 42%)`);
            }

            sparkleColor = sparkle;

            return result;
        }

        function drawMesh() {
            const near = new Path2D();
            const far = new Path2D();
            const crest = ripple ? new Path2D() : undefined;

            for (let row = 0; row <= latitudeSteps; row++) {
                for (let column = 0; column < longitudeSteps; column++) {
                    project(mesh[row][column], points[row][column]);
                }
            }

            function segment(start, end) {
                const path = start.z + end.z >= 0 ? near : far;
                path.moveTo(start.x, start.y);
                path.lineTo(end.x, end.y);

                if (crest && path === near && start.glow + end.glow > 1.2) {
                    crest.moveTo(start.x, start.y);
                    crest.lineTo(end.x, end.y);
                }
            }

            for (let row = 0; row <= latitudeSteps; row++) {
                for (let column = 0; column < longitudeSteps; column++) {
                    const point = points[row][column];

                    if (row > 0 && row < latitudeSteps) {
                        segment(point, points[row][(column + 1) % longitudeSteps]);
                    }

                    if (row < latitudeSteps) {
                        segment(point, points[row + 1][column]);
                    }
                }
            }

            context.strokeStyle = color;
            context.lineWidth = 0.55;
            context.globalAlpha = 0.21 + 0.13 * activity;
            context.stroke(far);
            context.lineWidth = 2.4;
            context.globalAlpha = 0.11 + 0.07 * activity;
            context.stroke(near);
            context.lineWidth = 0.75;
            context.globalAlpha = 0.87 + 0.13 * activity;
            context.stroke(near);

            if (crest) {
                const crestGlow = ripple ? rippleGlow : 0.68;
                context.lineWidth = 3.4;
                context.globalAlpha = crestGlow * 0.3;
                context.stroke(crest);
                context.lineWidth = 1.6;
                context.globalAlpha = crestGlow;
                context.stroke(crest);
            }
        }

        function drawBeads() {
            const idleCount = size < 500 ? 440 : 760;
            const activeCount = size < 500 ? 900 : beads.length;
            const count = Math.round(idleCount + (activeCount - idleCount) * activity);
            const chat = isChat();

            for (let index = 0; index < count; index++) {
                const bead = beads[index];
                const phase = bead.phase + particleTime * bead.speed;
                const pulse = 0.5 + 0.5 * Math.sin(phase * 1.4);
                const motion = activity;
                const orbit = activeTime * (0.65 + bead.speed * 1.45) * (index % 2 === 0 ? 1 : -1);
                const longitude = chat
                    ? bead.longitude + 0.038 * Math.sin(phase) + motion * (orbit + 0.16 * Math.sin(orbit * 2.1 + bead.phase * 2.3))
                    : bead.longitude + (0.038 + 0.11 * motion) * Math.sin(phase);

                if (bead.halo) {
                    const distance = radius * (chat
                        ? bead.distance + 0.027 * Math.sin(phase) + motion * (0.075 * Math.cos(orbit * 1.7 - bead.phase * 1.9) + 0.035 * Math.sin(orbit * 3.2 + bead.phase))
                        : bead.distance + (0.027 + 0.06 * motion) * Math.sin(phase));
                    beadPoint.x = Math.cos(longitude) * distance;
                    beadPoint.y = Math.sin(longitude) * distance;
                    beadPoint.z = 0;
                    applyRipple(beadPoint, 0.5);
                } else {
                    const latitude = chat
                        ? bead.latitude + 0.026 * Math.cos(phase) + motion * (0.09 * Math.sin(orbit * 1.3 + bead.phase * 2.1) + 0.035 * Math.cos(orbit * 2.7 - bead.phase))
                        : bead.latitude + (0.026 + 0.05 * motion) * Math.cos(phase * (1 + 0.7 * motion));
                    project(direction(latitude, longitude), beadPoint);
                }

                const light = beadPoint.z < 0 ? 0.33 : 1;
                const glow = beadPoint.glow * (ripple ? rippleGlow : 0);
                const intensity = 1 + 0.6 * activity;
                const dot = intensity * bead.size * (0.82 + 0.28 * pulse + 0.6 * glow) * Math.max(0.67, size / 760);
                context.fillStyle = sparkleColor;
                context.globalAlpha = light * Math.min(1, 0.44 + 0.38 * activity + 0.52 * pulse + glow);
                context.beginPath();
                context.arc(beadPoint.x, beadPoint.y, dot, 0, turn);
                context.fill();
            }
        }

        function draw() {
            if (!Number.isFinite(radius) || radius <= 0) return;

            reasoning = isReasoning();

            if (ripple) {
                const progress = (time - ripple.start) / rippleDuration;

                if (progress >= 1) {
                    ripple = undefined;
                } else {
                    rippleFront = progress * 2.5;
                    rippleGlow = Math.min(progress * 18, 1) * (1 - progress);
                    rippleStrength = radius * 0.0425 * rippleGlow;
                }
            }

            const scale = canvas.width / size;
            context.setTransform(scale, 0, 0, scale, canvas.width / 2, canvas.height / 2);
            color = gradient();
            context.clearRect(-size / 2, -size / 2, size, size);
            drawMesh();
            drawBeads();
            context.globalAlpha = 1;
        }

        function resize() {
            const nextSize = canvas.offsetWidth;

            if (!Number.isFinite(nextSize) || nextSize <= 0) {
                return;
            }

            const pixels = Math.round(nextSize * Math.min(devicePixelRatio, 2));
            if (!Number.isFinite(pixels) || pixels <= 0) {
                return;
            }

            if (size === nextSize && canvas.width === pixels && canvas.height === pixels) {
                return;
            }

            size = nextSize;
            canvas.width = canvas.height = pixels;
            radius = size * 0.38;
            const scale = pixels / size;
            context.setTransform(scale, 0, 0, scale, pixels / 2, pixels / 2);
            draw();
        }

        function tick(now) {
            if (previous !== undefined) {
                const delta = Math.min(now - previous, 50) / 1000;
                activity += ((isReasoning() ? 1 : 0) - activity) * (1 - Math.exp(-delta / 1.6));
                const motionRate = 1 + (isChat() ? idleMotionRate - 1 : 0) * (1 - activity);
                time += delta * (isChat() ? idleMotionRate : 1);
                particleTime += delta * (motionRate + 11 * activity);
                activeTime = isChat() ? activeTime + delta * activity : 0;
            }

            previous = now;
            draw();
            frame = requestAnimationFrame(tick);
        }

        function syncMotion() {
            cancelAnimationFrame(frame);
            previous = undefined;

            if (reducedMotion.matches) {
                ripple = undefined;
                draw();
            } else if (!document.hidden) {
                frame = requestAnimationFrame(tick);
            }
        }

        resize();
        syncMotion();
        trigger.addEventListener("click", startRipple, { signal: listeners.signal });
        canvas.addEventListener("contextrestored", () => {
            size = undefined;
            resize();
            syncMotion();
        }, { signal: listeners.signal });
        // Layout changes can resize the canvas without a window resize event.
        const resizeObserver = new ResizeObserver(resize);
        resizeObserver.observe(canvas);
        const reasoningObserver = new MutationObserver(() => {
            const emotion = isChat() ? scene?.dataset.orbEmotion || "" : "";

            if (emotion !== lastEmotion) {
                emotionFrom = displayedColors?.map((channels) => [...channels]);
                sparkleFrom = displayedSparkles?.map((channels) => [...channels]);
                emotionStarted = performance.now();
                lastEmotion = emotion;
            }

            syncMotion();
        });

        if (scene) reasoningObserver.observe(scene, { attributes: true, attributeFilter: ["class", "data-reasoning", "data-orb-emotion"] });
        reasoningObserver.observe(document.documentElement, { attributes: true, attributeFilter: ["class"] });

        window.addEventListener("resize", resize, { signal: listeners.signal });

        // Re-arm when zoom or moving between displays changes pixel density.
        function watchPixelRatio() {
            const resolution = matchMedia(`(resolution: ${devicePixelRatio}dppx)`);
            resolution.addEventListener("change", () => {
                resize();
                watchPixelRatio();
            }, { once: true, signal: listeners.signal });
        }

        watchPixelRatio();
        function resume() {
            if (document.hidden) {
                needsRefresh = true;
            } else if (needsRefresh) {
                needsRefresh = false;
                size = undefined;
                resize();
            }

            syncMotion();
        }

        window.addEventListener("blur", () => { needsRefresh = true; }, { signal: listeners.signal });
        window.addEventListener("focus", resume, { signal: listeners.signal });
        document.addEventListener("visibilitychange", resume, { signal: listeners.signal });
        reducedMotion.addEventListener("change", syncMotion, { signal: listeners.signal });
        return () => {
            listeners.abort();
            resizeObserver.disconnect();
            reasoningObserver.disconnect();
            cancelAnimationFrame(frame);
        };
    }
});
