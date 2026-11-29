# Backlog

## Orb

1. Changes colors based on emotion.
2. Animation should change when speaking to match voice.

## Model Configs

Create unified model config type that is configured via environment variables
for binary containers.

## Worker Healthchecks

Add http endpoints for metrics/health to workers for observability.

## Platt Scaling

Add platt scaling weights to models in database and read/write to them.

## Frontend

1. Add a Cmd+Shift+P command palette.
2. Replace the dev-tools overlay with draggable, resizable command windows.
3. Add universal search UI across chats, messages, memories, and artifacts.
4. render Widgets
5. message replies
6. chat threads
7. Replace the static context-window meter with a live context-usage indicator.
8. Add slash commands to the chat composer.
9. Speak chat message content should play as audio.

## Integrations

1. Add MCP plugin support.
2. Add OpenAI-compatible Responses API support.

## Logs/Tracing

Add a new logs view that is a live trace/log stream that can be used to
trace actions to linked stored data.

## AI

- add streaming support.
- add event dispatch to context.
- add ability to specify DataSource to use for all retrival of model files.
- pass `Context<'_>` through all layers of AI crates.
