use crate::{
    Chat, ChatAgentMessage, ChatMessage, ChatMessageContent, ChatMessageContentPart, ChatMessageRole, ChatSystemMessage,
    ChatToolMessage, ChatUserMessage, Document, Parse, Parser, Tag, Tool, ToolCall,
};

const IM_START: &str = "<|im_start|>";
const IM_END: &str = "<|im_end|>";

pub fn parse_chat(p: &mut Parser<'_>) -> nim_error::Result<Chat> {
    let mut chat = Chat::default();

    while !p.is_eof() {
        p.take_while(char::is_whitespace);

        if p.is_eof() {
            break;
        }

        p.take_exact(IM_START)
            .ok_or_else(|| p.error("expected ChatML message start"))?;
        let header = p.take_until('\n').ok_or_else(|| p.error("expected ChatML message role"))?;
        p.take_char();

        if p.is_eof() && header == "assistant" {
            break;
        }

        let (role, name) = parse_header(header)?;
        let Some(content) = p.take_until_exact(IM_END) else {
            if role == "assistant" || role == "agent" {
                chat.messages.push(parse_message_with_role(role, name, p.take_remaining())?);
                break;
            }

            return Err(p.error("unterminated ChatML message"));
        };

        p.take_exact(IM_END).expect("ChatML message end was found");

        match role {
            "system"
                if name.is_none()
                    && (content.trim_start().starts_with("<tools>")
                        || content.trim_start().starts_with("# Tools")
                        || content.contains("\n\n# Tools\n\nYou may call one or more functions")) =>
            {
                if let Some((instructions, _)) = content.split_once("\n\n# Tools\n\nYou may call one or more functions") {
                    chat.messages.push(
                        ChatSystemMessage {
                            role: ChatMessageRole::System,
                            name: None,
                            content: ChatMessageContent::parse(&mut Parser::from_src(instructions))?,
                            extra: Default::default(),
                        }
                        .into(),
                    );
                }

                let start = content
                    .rfind("<tools>")
                    .ok_or_else(|| p.error("invalid ChatML tools section"))?;
                let end = content
                    .rfind("</tools>")
                    .ok_or_else(|| p.error("invalid ChatML tools section"))?
                    + "</tools>".len();
                chat.tools.extend(parse_tools(&content[start..end])?);
            }
            "user" if name.is_none() && content.trim_start().starts_with("<tool_response>") => {
                let mut tools = Parser::from_src(content);
                let mut responses = Vec::new();

                while !tools.is_eof() {
                    tools.take_while(char::is_whitespace);

                    if tools.is_eof() {
                        break;
                    }

                    tools.parse_open_tag(Tag::ToolResponse)?;
                    let value = tools
                        .take_until_exact(Tag::ToolResponse.close())
                        .ok_or_else(|| tools.error("unterminated ChatML tool response"))?;
                    tools.parse_close_tag(Tag::ToolResponse)?;
                    let value = value.strip_prefix('\n').unwrap_or(value);
                    let value = value.strip_suffix('\n').unwrap_or(value);
                    let content = if value.is_empty() {
                        None
                    } else if [
                        Tag::Think,
                        Tag::Json,
                        Tag::Url,
                        Tag::Widget,
                        Tag::Image,
                        Tag::Audio,
                        Tag::Video,
                        Tag::Speak,
                        Tag::Artifact,
                    ]
                    .iter()
                    .any(|tag| value.contains(tag.open()))
                    {
                        Some(ChatMessageContent::parse(&mut Parser::from_src(value))?)
                    } else {
                        Some(ChatMessageContent::String(value.to_string()))
                    };

                    responses.push(content);
                }

                let Some(ChatMessage::Agent(agent)) = chat.messages.last() else {
                    return Err(p.error("ChatML tool responses have no preceding calls"));
                };

                if responses.len() > agent.tool_calls.len() {
                    return Err(p.error("ChatML tool responses exceed preceding calls"));
                }

                let responses: Vec<_> = agent
                    .tool_calls
                    .iter()
                    .zip(responses)
                    .map(|(call, content)| ChatToolMessage {
                        tool_call_id: call.id.clone(),
                        content,
                        extra: Default::default(),
                    })
                    .collect();

                chat.messages.extend(responses.into_iter().map(Into::into));
            }
            "system" if name.is_none() && content.trim_start().starts_with("<documents>") => {
                chat.documents.extend(parse_documents(content)?)
            }
            _ => chat.messages.push(parse_message_with_role(role, name, content)?),
        }
    }

    Ok(chat)
}

pub fn parse_message(p: &mut Parser<'_>) -> nim_error::Result<ChatMessage> {
    Ok(parse_agent_message(p)?.into())
}

fn parse_header(header: &str) -> nim_error::Result<(&str, Option<String>)> {
    let (role, attributes) = header.split_once(' ').unwrap_or((header, ""));

    if attributes.is_empty() {
        return Ok((role, None));
    }

    let name = attributes
        .strip_prefix("name=")
        .and_then(|value| serde_json::from_str(value).ok())
        .ok_or_else(|| nim_error::Diagnostic::message("invalid ChatML message name"))?;
    Ok((role, Some(name)))
}

fn parse_message_with_role(role: &str, name: Option<String>, src: &str) -> nim_error::Result<ChatMessage> {
    let mut p = Parser::from_src(src);

    match role {
        "system" | "developer" => Ok(ChatSystemMessage {
            role: if role == "developer" {
                ChatMessageRole::Developer
            } else {
                ChatMessageRole::System
            },
            name,
            content: ChatMessageContent::parse(&mut p)?,
            extra: Default::default(),
        }
        .into()),
        "user" => Ok(ChatUserMessage {
            name,
            content: ChatMessageContent::parse(&mut p)?,
            extra: Default::default(),
        }
        .into()),
        "assistant" | "agent" => Ok(parse_agent_message_with_name(&mut p, name)?.into()),
        _ => Err(nim_error::Diagnostic::message("unsupported ChatML message role")),
    }
}

pub fn parse_agent_message(p: &mut Parser<'_>) -> nim_error::Result<ChatAgentMessage> {
    parse_agent_message_with_name(p, None)
}

fn parse_agent_message_with_name(p: &mut Parser<'_>, name: Option<String>) -> nim_error::Result<ChatAgentMessage> {
    let src = p.take_remaining();
    let mut scanner = Parser::from_src(src);
    let mut text = String::new();
    let mut tool_calls = Vec::new();
    let mut empty_thinking = Vec::new();

    while !scanner.is_eof() {
        let offset = scanner.span().start();

        if let Some(end) = scanner.seek_code_end(offset) {
            text.push_str(
                scanner
                    .take_to_offset(end)
                    .ok_or_else(|| scanner.error("invalid code block"))?,
            );
            continue;
        }

        if scanner.starts_with_tag() {
            let mut tool_call = scanner.clone();

            if scanner.starts_with(Tag::ToolCall.open()) {
                let value = tool_call.parse_tagged_json(Tag::ToolCall)?;
                let mut value = value.as_object().cloned().ok_or_else(|| scanner.error("invalid tool call"))?;

                if !value.contains_key("args")
                    && let Some(arguments) = value.remove("arguments")
                {
                    value.insert("args".into(), arguments);
                }

                if !value.contains_key("id") {
                    use rand::distr::SampleString;
                    value.insert(
                        "id".into(),
                        rand::distr::Alphanumeric.sample_string(&mut rand::rng(), 16).into(),
                    );
                }

                tool_calls.push(serde_json::from_value::<ToolCall>(value.into())?);
                scanner = tool_call;
                continue;
            }

            let mut content = scanner.clone();

            if let Ok(part) = ChatMessageContentPart::parse(&mut content) {
                let value = scanner
                    .take_to_offset(content.span().start())
                    .ok_or_else(|| scanner.error("invalid message content"))?;

                if matches!(part, ChatMessageContentPart::Thinking { thinking } if thinking.is_empty()) {
                    empty_thinking.push(text.len()..text.len() + value.len());
                }

                text.push_str(value);
                continue;
            }
        }

        text.push(scanner.take_char().expect("scanner is not at eof"));
    }

    if !tool_calls.is_empty() {
        for range in empty_thinking.into_iter().rev() {
            text.replace_range(range, "");
        }
    }

    let content = (!text.trim().is_empty())
        .then(|| ChatMessageContent::parse(&mut Parser::from_src(&text)))
        .transpose()?;

    Ok(ChatAgentMessage {
        name,
        content,
        tool_calls,
        annotations: Vec::new(),
        extra: Default::default(),
    })
}

pub fn parse_tools(src: &str) -> nim_error::Result<Vec<Tool>> {
    let values: Vec<serde_json::Value> = parse_section(src, "tools")?;

    values
        .into_iter()
        .map(|value| {
            if let Some(function) = value.get("function").and_then(serde_json::Value::as_object) {
                let mut tool = function.clone();

                if let Some(params) = tool.remove("parameters") {
                    tool.insert("params".into(), params);
                }

                Ok(serde_json::from_value(tool.into())?)
            } else {
                Ok(serde_json::from_value(value)?)
            }
        })
        .collect()
}

pub fn parse_documents(src: &str) -> nim_error::Result<Vec<Document>> {
    parse_section(src, "documents")
}

fn parse_section<T: serde::de::DeserializeOwned>(src: &str, name: &str) -> nim_error::Result<Vec<T>> {
    let src = src.trim();
    let opening = format!("<{name}>");
    let closing = format!("</{name}>");
    let body = src
        .strip_prefix(&opening)
        .and_then(|value| value.strip_suffix(&closing))
        .ok_or_else(|| nim_error::Diagnostic::message(format!("invalid ChatML {name} section")))?;
    let mut p = Parser::from_src(body.trim());
    let mut values = Vec::new();

    while !p.is_eof() {
        p.take_while(char::is_whitespace);

        if p.is_eof() {
            break;
        }

        values.push(serde_json::from_value(p.parse_json()?)?);
    }

    Ok(values)
}
