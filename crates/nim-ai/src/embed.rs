use crate::Model;

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq)]
pub enum Pooling {
    #[default]
    Mean,
    Cls,
    Max,
    LastToken,
}

pub trait Embed: Send + Sync {
    fn embed<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>>;

    fn embed_with<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: &'a EmbedOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move {
            options.validate()?;

            if options != &EmbedOptions::default() {
                return Err(nim_error::Diagnostic::message("model does not support embedding options"));
            }

            self.embed(model, input).await
        })
    }
}

#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedMode {
    #[default]
    Raw,
    Query,
    Document,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct EmbedOptions {
    pub mode: EmbedMode,
    pub instruction: Option<String>,
    pub dimensions: Option<usize>,
}

impl EmbedOptions {
    pub fn validate(&self) -> nim_error::Result<()> {
        if self.instruction.is_some() && self.mode != EmbedMode::Query {
            return Err(nim_error::Diagnostic::message("embedding instructions require query mode"));
        }

        Ok(())
    }
}
