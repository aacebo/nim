use crate::models::{Batch, Model};

#[derive(Copy, Clone)]
pub struct Context<'a> {
    model: &'a Model,
}

impl<'a> Context<'a> {
    pub fn new(model: &'a Model) -> Self {
        Self { model }
    }

    pub fn error(&self, message: impl std::fmt::Display) -> nim_error::Diagnostic {
        nim_error::Diagnostic::message(message).field("model", self.model.name())
    }

    pub fn encode(&self, text: &[&str]) -> nim_error::Result<Batch> {
        let encodings = self
            .tokenizer()?
            .encode_batch(text.to_vec(), true)
            .map_err(nim_error::Diagnostic::message)?;
        Batch::new(encodings, self.model.device())
    }

    pub fn encode_one(&self, text: &str) -> nim_error::Result<tokenizers::Encoding> {
        self.model
            .tokenizer()?
            .encode(text, true)
            .map_err(nim_error::Diagnostic::message)
    }
}

impl<'a> std::ops::Deref for Context<'a> {
    type Target = Model;

    fn deref(&self) -> &Self::Target {
        self.model
    }
}
