mod presence;
mod sampler;

pub use presence::*;
pub use sampler::*;

pub fn forward(
    input: &candle_core::Tensor,
    offset: usize,
    forward: impl FnMut(&candle_core::Tensor, usize) -> nim_error::Result<candle_core::Tensor>,
) -> nim_error::Result<candle_core::Tensor> {
    forward_with_chunk(input, offset, 512, forward)
}

pub(crate) fn forward_with_chunk(
    input: &candle_core::Tensor,
    offset: usize,
    chunk_size: usize,
    mut forward: impl FnMut(&candle_core::Tensor, usize) -> nim_error::Result<candle_core::Tensor>,
) -> nim_error::Result<candle_core::Tensor> {
    const PREFILL_THRESHOLD: usize = 2048;

    let length = input.dim(1)?;

    if !input.device().is_metal() || length < PREFILL_THRESHOLD && chunk_size == 512 {
        return forward(input, offset);
    }

    let mut position = 0;

    while length - position > chunk_size {
        let chunk = input.narrow(1, position, chunk_size)?;
        forward(&chunk, offset + position)?;
        position += chunk_size;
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

pub(crate) fn incremental(
    previous: &mut Vec<nim_chat::ChatMessageContentDelta>,
    event: nim_chat::ChatMessageContentEvent,
) -> Option<nim_chat::ChatMessageContentEvent> {
    use nim_chat::{ChatMessageContentDelta as Delta, ChatMessageContentEvent as Event};

    let Event::Replace { content } = event else {
        if matches!(event, Event::Reset) {
            previous.clear();
        }

        return Some(event);
    };

    if *previous == content {
        return None;
    }

    let append = if previous.len() == content.len()
        && !content.is_empty()
        && previous[..previous.len() - 1] == content[..content.len() - 1]
    {
        match (previous.last().unwrap(), content.last().unwrap()) {
            (Delta::Thinking { thinking: old }, Delta::Thinking { thinking: new }) => new
                .strip_prefix(old)
                .filter(|suffix| !suffix.is_empty())
                .map(|suffix| Delta::Thinking { thinking: suffix.into() }),
            (Delta::Text { text: old }, Delta::Text { text: new }) => new
                .strip_prefix(old)
                .filter(|suffix| !suffix.is_empty())
                .map(|suffix| Delta::Text { text: suffix.into() }),
            (
                Delta::ToolCallDelta {
                    id: old_id,
                    arguments: old,
                },
                Delta::ToolCallDelta { id, arguments },
            ) if old_id == id => {
                arguments
                    .strip_prefix(old)
                    .filter(|suffix| !suffix.is_empty())
                    .map(|suffix| Delta::ToolCallDelta {
                        id: id.clone(),
                        arguments: suffix.into(),
                    })
            }
            _ => None,
        }
    } else {
        None
    };

    *previous = content.clone();
    Some(match append {
        Some(content) => Event::Append { content },
        None => Event::Replace { content },
    })
}
