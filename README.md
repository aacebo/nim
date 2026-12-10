# Neural Intelligence Mesh

![Nim's landing screen](assets/landing.png)

A continual-learning multi-modal language model.

This projects goal is to model how the human brain functions as closely as possible
using small models, large models, and equivalent transports.

## Navigation

> [!TIP]
> Select Chat to start a conversation or Memory to browse stored memories.

![Nim's main menu](assets/menu.png)

## What Does This Mean?

1. Small/large models are used to mimick how different regions of the brain work.
2. Those different regions communicate with one another as a DAG in the same way our brains do.
3. Data is modelled/stored as similarly to how the human brain stores it as possible.

## Chat

> [!TIP]
> Use the composer to send a message. The attachment button adds files as artifacts, and the button in the upper-left opens chat history.

![Chat composer](assets/chat.png)

> [!TIP]
> Expand the activity above a response to inspect the model's thinking. The response also has controls for copying, viewing details, and inspecting statistics.

![Chat message and activity](assets/message.png)

> [!TIP]
> The message dialog shows the response's summary, confidence, salience, strength, and annotations. Use its tabs to inspect the original content, task events, or JSON.

![Message details dialog](assets/message_dialog.png)

> [!TIP]
> Tool calls appear in the response activity. Expand a call to see the result returned to the model.

![Tool call and result](assets/tool_call.png)

## Why?

I've long since been curious if by modeling a system like this after the human brain we could create
a more intelligent, self sufficient, and cost effective/performant intelligence.

Rephrased, can you make/train a general purpose intelligence model built on a network of 
smaller models more speicific to one given task?

## Artifacts

> [!TIP]
> The artifact dialog shows its summary, file metadata, scores, and annotations. Its tabs also provide access to the content, events, and JSON.

![Artifact details dialog](assets/artifact_dialog.png)

> [!TIP]
> The Content tab previews an image artifact, and the download button saves the original file.

![Image artifact content](assets/artifact_dialog_content_image.png)

## Goals

1. Multi-modal input/output
2. Sleep cycle powered live learning
3. Emotions - implemented how the human brain works
4. Creativity - the ability to form unique/novel ideas
5. Self-awareness - the ability to have a sense of self like all humans do, with whats and needs

```mermaid
flowchart TD
    A["Input tokens<br/>Token embeddings"]
    B["NIM neural network<br/>Learned layers + parameters"]
    C["Memory integration<br/>Retrieve and integrate relevant memories"]
    D["Prediction head<br/>Next-token probability distribution"]
    E["Token sampling<br/>Select and append next token"]

    A --> B
    B --> C
    C --> D
    D --> E
    E -.->|Autoregressive feedback| A

    classDef default fill:#17191c,stroke:#657380,color:#e5e7eb,stroke-width:1.5px
    classDef memory fill:#dbe8f6,stroke:#71a8db,color:#214e74,stroke-width:2px

    class C memory
```

```mermaid
flowchart TD
    Q["Qwen pretrained weights"]
    LM["NIM language model<br/>Inference + active adapters"]

    Q --> LM

    LM --> A["Awake cycle<br/>Observe + remember<br/>Optional rapid adaptation"]
    LM --> S["Sleep cycle<br/>Replay + train<br/>Evaluate + consolidate"]

    A --> M["Persistent memory + replay buffer<br/>Experiences, feedback, provenance"]
    S --> M

    M -.->|Feedback loop| LM
    M --> P["Validated adapter promotion / rollback"]

    classDef model fill:#4984bb22,stroke:#4984bb,color:#4984bb
    classDef awake fill:#3b9e8a22,stroke:#3b9e8a,color:#3b9e8a
    classDef sleep fill:#aa834822,stroke:#aa8348,color:#aa8348
    classDef neutral fill:#8395aa22,stroke:#8395aa,color:#8395aa

    class LM model
    class A awake
    class S sleep
    class Q,M neutral
    class P awake
```

## Memory timeline

> [!TIP]
> Select a memory on the timeline to inspect its summary and linked artifacts in the detail panel. Use the timeline and graph controls to change views.

![Memory timeline and details](assets/timeline.png)

## Offline development

Set `SEARXNG_SECRET` to a private, randomly generated value before starting the
Compose stack or `just metal up`. SearXNG is available at
`http://127.0.0.1:8080` on the host and `http://searxng:8080` to Compose
services. Verify its JSON API with:

```sh
curl --get http://127.0.0.1:8080/search --data-urlencode 'q=searxng' --data 'format=json'
```

While connected, prepare the Docker images, Rust toolchain, Cargo dependencies,
and release binaries:

```sh
just prepare-offline
```

The recipe stops on failure and can be rerun. It does not recreate running
services. While online, run the local text, embedding, audio, and vision requests
you intend to use so their model assets are cached in `.cache`.

Start the prepared stack without internet access:

```sh
docker compose -f compose.yaml -f compose.offline.yaml up -d --no-build --pull never
```

After editing source, rerun the affected service, for example:

```sh
docker compose -f compose.yaml -f compose.offline.yaml restart text
```

The service recompiles the mounted source with locked, offline Cargo dependencies.
Rust 1.99.1, rustfmt, and clippy are installed in the development images. Cargo
registry/git caches and release build output use shared named volumes. PostgreSQL,
NATS, and observability data also use named volumes; model assets use `.cache`.
Keep these volumes and `.cache` between sessions; `docker compose down -v` removes
prepared volumes. If an existing PostgreSQL container has data in an anonymous
volume, back it up and restore it into the new named volume before recreating it.

New dependencies, image changes, or uncached models require online preparation
again. Internet URLs still require connectivity. The offline
override disables Cargo networking and image pulls; it preserves local service
networking and does not block every application's outbound traffic.

Before departure, disconnect external networking and recreate the stack with the
offline startup command plus `--force-recreate`. Check `/health` at
`http://localhost:9999`, PostgreSQL readiness, NATS, and Grafana at
`http://localhost:3000`. Use the requests in `http.collection.yaml` with local
`assets/dog.png` and `assets/dog.wav`, a text artifact, a chat message, and memory
recall. Wait for worker completion and inspect `docker compose logs` for failures;
model loading alone does not verify inference. Edit source and restart a worker
to confirm recompilation. Recreate containers again and confirm database records
and cached models remain available.
