export DATABASE_URL := "postgres://admin:admin@127.0.0.1:5432/main"
export NATS_URL := "nats://127.0.0.1:4222"
export STAGING_DIR := justfile_directory() / ".staging"

all:
    #!/usr/bin/env bash
    set -euo pipefail
    pids=()
    cleanup() {
        status=$?
        trap - EXIT INT TERM
        running=()

        while IFS= read -r pid; do running+=("$pid"); done < <(jobs -pr)

        if ((${#running[@]} > 0)); then kill -TERM "${running[@]}" 2>/dev/null || true; fi

        for ((attempt = 0; attempt < 50; attempt++)); do
            running=()

            while IFS= read -r pid; do running+=("$pid"); done < <(jobs -pr)

            if ((${#running[@]} == 0)); then break; fi

            sleep 0.1
        done

        running=()

        while IFS= read -r pid; do running+=("$pid"); done < <(jobs -pr)

        if ((${#running[@]} > 0)); then kill -KILL "${running[@]}" 2>/dev/null || true; fi

        for pid in "${pids[@]}"; do wait "$pid" 2>/dev/null || true; done
        exit "$status"
    }
    trap cleanup EXIT
    trap 'exit 130' INT TERM
    if listener=$(lsof -nP -iTCP:9999 -sTCP:LISTEN); then
        printf '%s\n' "$listener" >&2
        exit 1
    fi
    PORT=9999 target/release/nim-gateway &
    gateway=$!
    pids+=("$gateway")
    while ! curl -fsS http://127.0.0.1:9999/health >/dev/null; do
        if ! kill -0 "$gateway" 2>/dev/null; then wait "$gateway"; exit $?; fi
        sleep 0.25
    done
    target/release/nim-sleep &
    sleep_pid=$!
    pids+=("$sleep_pid")
    wait "$sleep_pid"
    for service in nim-encode nim-exec nim-text nim-audio nim-vision; do
        "target/release/$service" &
        pids+=("$!")
    done
    wait "$gateway"

up:
    docker compose -p nim -f compose.services.yaml -f compose.observability.yaml up -d
    cargo build --workspace --release --locked
    just metal all
