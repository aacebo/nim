use std::collections::BTreeMap;

use crate::{ChatMessage, Document, Tool};

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Chat {
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<Tool>,
    pub documents: Vec<Document>,
    pub vision: bool,
    pub audio: bool,
    pub max_tokens: Option<usize>,
    pub max_thinking_tokens: Option<usize>,
    pub beams: Option<usize>,
    pub temperature: Option<f64>,
    pub top_p: Option<f64>,
    pub presence_penalty: Option<f64>,

    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Chat {
    pub fn validate(&self) -> nim_error::Result<()> {
        if self.beams == Some(0) || self.max_tokens == Some(0) {
            return Err(nim_error::Diagnostic::message(
                "beams and max_tokens must be greater than zero",
            ));
        }

        if self.max_thinking_tokens == Some(0) {
            return Err(nim_error::Diagnostic::message(
                "max_thinking_tokens must be greater than zero",
            ));
        }

        if self.temperature.is_some_and(|value| !value.is_finite() || value < 0.0) {
            return Err(nim_error::Diagnostic::message("temperature must be finite and non-negative"));
        }

        if self
            .top_p
            .is_some_and(|value| !value.is_finite() || value <= 0.0 || value > 1.0)
        {
            return Err(nim_error::Diagnostic::message(
                "top_p must be finite and greater than zero and at most one",
            ));
        }

        if self
            .presence_penalty
            .is_some_and(|value| !value.is_finite() || !(0.0..=2.0).contains(&value))
        {
            return Err(nim_error::Diagnostic::message(
                "presence_penalty must be finite and between zero and two",
            ));
        }

        Ok(())
    }
}
