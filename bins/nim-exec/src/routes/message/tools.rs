use nim::chat::{ChatMessageContentPart, Tool, ToolCall, widgets};

pub fn definitions() -> nim::error::Result<Vec<Tool>> {
    let schema = widgets::schema()?;
    let params = schema
        .as_object()
        .cloned()
        .ok_or_else(|| nim::error::Diagnostic::message("invalid widget schema"))?;

    Ok(vec![Tool {
        name: "widget".into(),
        description: Some(
            "Display an interactive widget to the user. The widget has a body array of elements; buttons need an action unless they submit a form. Use a send action to send a message to the chat.".into(),
        ),
        params,
    }])
}

pub fn execute(call: &ToolCall) -> nim::error::Result<Option<ChatMessageContentPart>> {
    match call.name.as_str() {
        "widget" => {
            let value = serde_json::Value::Object(call.args.clone());
            let schema = widgets::schema()?;
            let validator = jsonschema::validator_for(&schema)
                .map_err(|error| nim::error::Diagnostic::message(format!("invalid widget schema: {error}")))?;

            validator
                .validate(&value)
                .map_err(|error| nim::error::Diagnostic::message(format!("invalid widget arguments: {error}")))?;
            let widget = serde_json::from_value::<widgets::Widget>(value)?;
            validate_buttons(&widget.body, false)?;

            Ok(Some(ChatMessageContentPart::Widget(widget)))
        }
        _ => Err(nim::error::Diagnostic::message(format!("unknown tool: {}", call.name))),
    }
}

fn validate_buttons(elements: &[widgets::Element], in_form: bool) -> nim::error::Result<()> {
    for element in elements {
        match element {
            widgets::Element::Button(button) if !in_form && button.action.is_none() => {
                return Err(nim::error::Diagnostic::message("buttons outside a form require an action"));
            }
            widgets::Element::Container(container) => validate_buttons(&container.body, in_form)?,
            widgets::Element::Grid(grid) => {
                for column in &grid.columns {
                    validate_buttons(&column.body, in_form)?;
                }

                for row in &grid.rows {
                    validate_buttons(&row.body, in_form)?;
                }
            }
            widgets::Element::Form(form) => validate_buttons(&form.body, true)?,
            _ => {}
        }
    }

    Ok(())
}
