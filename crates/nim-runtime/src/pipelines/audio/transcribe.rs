use nim_ai::{Artifact, ModelId};

use crate::pipelines::audio::AudioPipelines;

#[derive(Debug, Clone)]
pub struct AudioTranscribeOptions {
    pub model: ModelId,
    pub language: Option<String>,
    pub beams: Option<usize>,
    pub max_tokens: Option<usize>,
}

impl Default for AudioTranscribeOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id("openai/whisper-base").expect("built-in model ids are valid"),
            language: None,
            beams: None,
            max_tokens: None,
        }
    }
}

impl<'a> AudioPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn transcribe<T>(&self, input: &[T], options: AudioTranscribeOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<[u8]>,
    {
        let input = input.iter().map(|v| v.as_ref()).collect::<Vec<_>>();
        let ctx = self.context.load(&options.model).await?;
        let transcript_options = nim_ai::TranscribeOptions {
            beams: options.beams,
            max_tokens: options.max_tokens,
            language: options.language.as_deref(),
        };

        let transcripts = nim_ai::tasks::transcribe(ctx.model(), &input, transcript_options).await?;
        let text = transcripts.iter().map(|value| value.text.as_str()).collect::<Vec<_>>();
        let artifacts = ctx
            .pipelines()
            .text()
            .embed(&text, crate::pipelines::TextEmbedOptions { ..Default::default() })
            .await?;

        let artifacts = artifacts
            .into_iter()
            .zip(transcripts)
            .map(|(mut artifact, value)| {
                artifact.confidence = value.confidence;
                artifact
            })
            .collect::<Vec<_>>();
        Ok(artifacts)
    }
}
