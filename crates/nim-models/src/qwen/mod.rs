mod sampler;

pub use sampler::*;

pub fn forward(
    input: &candle_core::Tensor,
    offset: usize,
    mut forward: impl FnMut(&candle_core::Tensor, usize) -> nim_error::Result<candle_core::Tensor>,
) -> nim_error::Result<candle_core::Tensor> {
    const PREFILL_CHUNK: usize = 512;
    const PREFILL_THRESHOLD: usize = 2048;

    let length = input.dim(1)?;

    if !input.device().is_metal() || length < PREFILL_THRESHOLD {
        return forward(input, offset);
    }

    let mut position = 0;

    while length - position > PREFILL_CHUNK {
        let chunk = input.narrow(1, position, PREFILL_CHUNK)?;
        forward(&chunk, offset + position)?;
        position += PREFILL_CHUNK;
    }

    forward(&input.narrow(1, position, length - position)?, offset + position)
}

pub fn snapshot(raw: &str) -> nim_chat::ChatMessageContentEvent {
    let mut raw = raw.trim_end_matches('\u{fffd}');
    let mut thinking = "";

    if raw.trim_start().starts_with("<think>") {
        raw = raw.trim_start();
    }

    if let Some(value) = raw.strip_prefix("<think>") {
        if let Some((reasoning, rest)) = value.split_once("</think>") {
            thinking = reasoning;
            raw = rest;
        } else {
            thinking = value;
            raw = "";
        }
    }

    let thinking = thinking.rsplit_once('<').map_or(thinking, |(prefix, suffix)| {
        if "</think>".starts_with(&format!("<{suffix}")) {
            prefix
        } else {
            thinking
        }
    });

    let tags = [
        "<think>",
        "<tool_call>",
        "<tool_response>",
        "<json>",
        "<url>",
        "<widget>",
        "<image>",
        "<audio>",
        "<video>",
        "<speak>",
        "<artifact>",
    ];

    let boundary = raw.match_indices('<').find_map(|(index, _)| {
        let suffix = &raw[index..];
        tags.iter()
            .any(|tag| suffix.starts_with(tag) || tag.starts_with(suffix))
            .then_some(index)
    });

    let (text, tool) = if let Some(index) = boundary {
        let rest = &raw[index..];
        let tool = rest.strip_prefix("<tool_call>").map(|value| {
            let value = value.split_once("</tool_call>").map_or(value, |(content, _)| content);
            let value = value.rsplit_once('<').map_or(value, |(prefix, suffix)| {
                if "</tool_call>".starts_with(&format!("<{suffix}")) {
                    prefix
                } else {
                    value
                }
            });

            value.to_string()
        });

        (&raw[..index], tool)
    } else {
        (raw, None)
    };

    let mut content = Vec::new();

    if !thinking.is_empty() {
        content.push(nim_chat::ChatMessageContentDelta::Thinking {
            thinking: thinking.into(),
        });
    }

    if !text.is_empty() {
        content.push(nim_chat::ChatMessageContentDelta::Text { text: text.into() });
    }

    if let Some(arguments) = tool {
        content.push(nim_chat::ChatMessageContentDelta::ToolCallDelta {
            id: "pending".into(),
            arguments,
        });
    }

    nim_chat::ChatMessageContentEvent::Replace { content }
}
