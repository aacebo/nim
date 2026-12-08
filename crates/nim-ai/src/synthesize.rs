use crate::Model;

pub trait Synthesize: Send + Sync {
    fn synthesize<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a str],
        options: SynthesizeOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<u8>>> + Send + 'a>>;
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SpeechRate {
    Slow,
    #[default]
    Normal,
    Fast,
}

#[derive(Debug, Default, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SynthesizeOptions {
    pub speed: Option<SpeechRate>,
    pub voice: Option<String>,
    pub language: Option<String>,
}

impl SynthesizeOptions {
    pub fn validate(&self) -> nim_error::Result<()> {
        if self.voice.as_ref().is_some_and(|voice| voice.trim().is_empty()) {
            return Err(nim_error::Diagnostic::message("voice must not be empty"));
        }

        if self.language.as_ref().is_some_and(|language| language.trim().is_empty()) {
            return Err(nim_error::Diagnostic::message("language must not be empty"));
        }

        Ok(())
    }
}
