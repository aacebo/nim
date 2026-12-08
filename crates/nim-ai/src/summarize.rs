use crate::{Model, TextOutput};

pub trait Summarize: Send + Sync {
    fn summarize<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: SummarizeOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<TextOutput>>> + Send + 'a>>;
}

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize)]
pub struct SummarizeOptions {
    pub max_tokens: Option<usize>,
    pub beams: Option<usize>,
}

impl SummarizeOptions {
    pub fn validate(&self) -> nim_error::Result<()> {
        if self.beams == Some(0) || self.max_tokens == Some(0) {
            return Err(nim_error::Diagnostic::message(
                "beams and max_tokens must be greater than zero",
            ));
        }

        Ok(())
    }
}
