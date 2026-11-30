use crate::{
    Chat, ChatAgentMessage, ChatMessage, ChatMessageRole, ChatSystemMessage, ChatToolMessage, ChatUserMessage, Document, Tag,
    Tool, ToolCall,
    render::{Formatter, Render},
};

const IM_START: &str = "<|im_start|>";
const IM_END: &str = "<|im_end|>";

pub fn render_chat(f: &mut Formatter, chat: &Chat) -> nim_error::Result<()> {
    if !chat.tools.is_empty() {
        render_header(f, "system", None)?;
        f.writeln("# Tools\n\nYou may call one or more functions to assist with the user query.\n\nYou are provided with function signatures within <tools></tools> XML tags:\n<tools>")
            .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;

        for tool in &chat.tools {
            render_tool(f, tool)?;
            f.writeln("").map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
        }

        f.writeln(format!("</tools>\n\nFor each function call, return a JSON object with function name and arguments within <tool_call></tool_call> XML tags:\n<tool_call>\n{{\"name\": <function-name>, \"arguments\": <args-json-object>}}\n</tool_call>{IM_END}"))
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

    let mut messages = chat.messages.iter().peekable();

    while let Some(message) = messages.next() {
        if let ChatMessage::Tool(tool) = message {
            render_header(f, "user", None)?;
            render_tool_response(f, tool)?;

            while let Some(ChatMessage::Tool(tool)) = messages.peek() {
                render_tool_response(f, tool)?;
                messages.next();
            }

            f.writeln(IM_END).map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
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
        ChatMessage::Agent(message) => render_agent_message(f, message),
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

pub fn render_agent_message(f: &mut Formatter, message: &ChatAgentMessage) -> nim_error::Result<()> {
    render_header(f, "assistant", message.name.as_deref())?;

    if let Some(content) = &message.content {
        content.render(f)?;
    }

    for call in &message.tool_calls {
        render_tool_call(f, call)?;
    }

    f.writeln(IM_END).map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

fn render_tool_message(f: &mut Formatter, message: &ChatToolMessage) -> nim_error::Result<()> {
    render_header(f, "user", None)?;
    render_tool_response(f, message)?;
    f.writeln(IM_END).map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

fn render_tool_response(f: &mut Formatter, message: &ChatToolMessage) -> nim_error::Result<()> {
    f.write(Tag::ToolResponse.open())
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    f.write(serde_json::to_string(message)?)
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    f.writeln(Tag::ToolResponse.close())
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

pub fn render_tool(f: &mut Formatter, tool: &Tool) -> nim_error::Result<()> {
    f.write(serde_json::to_string(&serde_json::json!({"type": "function", "function": {"name": tool.name, "description": tool.description, "parameters": tool.params}}))?)
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)
}

pub fn render_tool_call(f: &mut Formatter, call: &ToolCall) -> nim_error::Result<()> {
    f.write(Tag::ToolCall.open())
        .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
    f.write(serde_json::to_string(
        &serde_json::json!({"name": call.name, "arguments": call.args}),
    )?)
    .map_err(nim_error::IntoDiagnostic::into_diagnostic)?;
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
