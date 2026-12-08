use crate::{MediaType, Model, TextOutput};

pub trait Caption: Send + Sync {
    fn caption<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: CaptionOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<TextOutput>>> + Send + 'a>>;
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CaptionOptions {
    pub media_type: MediaType,
    pub max_tokens: Option<usize>,
    pub beams: Option<usize>,
}

impl CaptionOptions {
    pub fn new(media_type: MediaType) -> Self {
        Self {
            media_type,
            max_tokens: None,
            beams: None,
        }
    }

    pub fn validate(&self) -> nim_error::Result<()> {
        if self.beams == Some(0) || self.max_tokens == Some(0) {
            return Err(nim_error::Diagnostic::message(
                "beams and max_tokens must be greater than zero",
            ));
        }

        Ok(())
    }
}
