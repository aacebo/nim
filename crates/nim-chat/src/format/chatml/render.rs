use crate::{
    Chat, ChatAgentMessage, ChatMessage, ChatMessageRole, ChatSystemMessage, ChatToolMessage, ChatUserMessage, Document, Tag,
    Tool, ToolCall,
    render::{Formatter, Render},
};

const IM_START: &str = "<|im_start|>";
const IM_END: &str = "<|im_end|>";

struct JsonFormatter;

impl serde_json::ser::Formatter for JsonFormatter {
    fn begin_array_value<W>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        if !first {
            writer.write_all(b", ")?;
        }

        Ok(())
    }

    fn begin_object_key<W>(&mut self, writer: &mut W, first: bool) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        if !first {
            writer.write_all(b", ")?;
        }

        Ok(())
    }

    fn begin_object_value<W>(&mut self, writer: &mut W) -> std::io::Result<()>
    where
        W: ?Sized + std::io::Write,
    {
        writer.write_all(b": ")
    }
}

pub fn render_chat(f: &mut Formatter, chat: &Chat) -> nim_error::Result<()> {
    let system = match chat.messages.first() {
        Some(ChatMessage::System(message)) if message.role == ChatMessageRole::System && message.name.is_none() => Some(message),
        _ => None,
    };

    if !chat.tools.is_empty() {
        render_header(f, "system", None)?;

        if let Some(message) = system {
            message.content.render(f)?;
            f.write("\n\n").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
        }

        f.writeln("# Tools\n\nYou may call one or more functions to assist with the user query.\n\nYou are provided with function signatures within <tools></tools> XML tags:\n<tools>")
            .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;

        for tool in &chat.tools {
            render_tool(f, tool)?;
            f.writeln("").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
        }

        f.writeln(format!("</tools>\n\nFor each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:\n<tool_call>\n{{\"name\": <function-name>, \"arguments\": <args-json-object>}}\n</tool_call>{IM_END}"))
            .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    }

    if !chat.documents.is_empty() {
        render_header(f, "system", None)?;
        f.writeln("<documents>").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;

        for document in &chat.documents {
            render_document(f, document)?;
            f.writeln("").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
        }

        f.writeln(format!("</documents>{IM_END}"))
            .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    }

    let mut messages = chat
        .messages
        .iter()
        .skip(usize::from(system.is_some() && !chat.tools.is_empty()))
        .peekable();

    while let Some(message) = messages.next() {
        if let ChatMessage::Tool(tool) = message {
            render_header(f, "user", None)?;
            render_tool_response(f, tool)?;

            while let Some(ChatMessage::Tool(tool)) = messages.peek() {
                f.writeln("").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
                render_tool_response(f, tool)?;
                messages.next();
            }

            f.writeln(IM_END).map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
        } else if let ChatMessage::Agent(agent) = message
            && messages.peek().is_none()
        {
            render_agent_message(f, agent, false)?;
        } else {
            render_message(f, message)?;
        }
    }

    if chat
        .messages
        .last()
        .is_none_or(|message| !matches!(message, ChatMessage::Agent(_)))
    {
        render_header(f, "assistant", None)?;
    }

    Ok(())
}

pub fn render_message(f: &mut Formatter, message: &ChatMessage) -> nim_error::Result<()> {
    match message {
        ChatMessage::System(message) => render_system_message(f, message),
        ChatMessage::User(message) => render_user_message(f, message),
        ChatMessage::Agent(message) => render_agent_message(f, message, true),
        ChatMessage::Tool(message) => render_tool_message(f, message),
    }
}

fn render_system_message(f: &mut Formatter, message: &ChatSystemMessage) -> nim_error::Result<()> {
    let role = match message.role {
        ChatMessageRole::System => "system",
        ChatMessageRole::Developer => "developer",
        _ => return Err(nim_error::Diagnostic::message("invalid system message role")),
    };

    render_header(f, role, message.name.as_deref())?;
    message.content.render(f)?;
    f.writeln(IM_END).map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

fn render_user_message(f: &mut Formatter, message: &ChatUserMessage) -> nim_error::Result<()> {
    render_header(f, "user", message.name.as_deref())?;
    message.content.render(f)?;
    f.writeln(IM_END).map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

fn render_agent_message(f: &mut Formatter, message: &ChatAgentMessage, complete: bool) -> nim_error::Result<()> {
    render_header(f, "assistant", message.name.as_deref())?;

    if let Some(content) = &message.content {
        content.render(f)?;
    }

    for (index, call) in message.tool_calls.iter().enumerate() {
        if index > 0 || message.content.is_some() {
            f.writeln("").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
        }

        render_tool_call(f, call)?;
    }

    if complete {
        f.writeln(IM_END).map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    }

    Ok(())
}

fn render_tool_message(f: &mut Formatter, message: &ChatToolMessage) -> nim_error::Result<()> {
    render_header(f, "user", None)?;
    render_tool_response(f, message)?;
    f.writeln(IM_END).map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

fn render_tool_response(f: &mut Formatter, message: &ChatToolMessage) -> nim_error::Result<()> {
    f.writeln(Tag::ToolResponse.open())
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;

    if let Some(content) = &message.content {
        content.render(f)?;
    }

    f.writeln("").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    f.write(Tag::ToolResponse.close())
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

pub fn render_tool(f: &mut Formatter, tool: &Tool) -> nim_error::Result<()> {
    f.write(format_json(&serde_json::json!({"type": "function", "function": {"name": tool.name, "description": tool.description, "parameters": tool.params}}))?)
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

pub fn render_tool_call(f: &mut Formatter, call: &ToolCall) -> nim_error::Result<()> {
    f.writeln(Tag::ToolCall.open())
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    f.write(format!(
        "{{\"name\": {}, \"arguments\": {}}}",
        serde_json::to_string(&call.name)?,
        format_json(&call.args)?
    ))
    .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    f.writeln("").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    f.write(Tag::ToolCall.close())
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

pub fn render_document(f: &mut Formatter, document: &Document) -> nim_error::Result<()> {
    f.write(serde_json::to_string(document)?)
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

fn render_header(f: &mut Formatter, role: &str, name: Option<&str>) -> nim_error::Result<()> {
    f.write(IM_START).map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    f.write(role).map_err(nim_error::IntoDiagnostic::into_diagnostic)?;

    if let Some(name) = name {
        f.write(format!(" name={}", serde_json::to_string(name)?))
            .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    }

    f.writeln("").map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

fn format_json(value: &impl serde::Serialize) -> nim_error::Result<String> {
    let mut serializer = serde_json::Serializer::with_formatter(Vec::new(), JsonFormatter);
    value.serialize(&mut serializer)?;
    String::from_utf8(serializer.into_inner()).map_err(nim_error::IntoDiagnostic::into_diagnostic)
}
