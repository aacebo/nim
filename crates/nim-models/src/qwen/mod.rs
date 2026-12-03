mod sampler;

pub use sampler::*;

pub(crate) fn snapshot(raw: &str) -> nim_chat::ChatMessageContentEvent {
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
