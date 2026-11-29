use nim_ai::{models::ModelRef, types::Artifact};

use crate::{TaskOptions, TaskSource, audio::AudioPipelines, task_run};

#[derive(Debug, Clone)]
pub struct AudioTranscribeOptions {
    pub model: ModelRef,
    pub language: Option<String>,
    pub beams: Option<usize>,
    pub max_tokens: Option<usize>,
    pub task: TaskOptions,
}

impl Default for AudioTranscribeOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer("openai/whisper-base").expect("built-in model ids are valid"),
            language: None,
            beams: None,
            max_tokens: None,
            task: Default::default(),
        }
    }
}

impl<'a> AudioPipelines<'a> {
    pub async fn transcribe<T>(&self, input: &[T], options: AudioTranscribeOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<[u8]>,
    {
        let model = crate::models::assert(&self._services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "audio_transcribe", &options, {
            let input = input.iter().map(|v| v.as_ref()).collect::<Vec<_>>();
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_transcribe().ok_or_else(|| model.cannot("transcribe"))?;
            let transcript_options = nim_ai::TranscribeOptions {
                beams: options.beams,
                max_tokens: options.max_tokens,
                language: options.language.as_deref(),
            };

            let transcripts = nim_ai::tasks::transcribe(capable, &model.context(), &input, transcript_options).await?;
            let embedding_options = crate::EmbeddingOptions::default();
            let embedding_model = nim_models::load(&embedding_options.model).await?;
            let embedder = embedding_model.as_embed().ok_or_else(|| embedding_model.cannot("embed"))?;
            let text = transcripts.iter().map(|value| value.text.as_bytes()).collect::<Vec<_>>();
            let vectors =
                nim_ai::tasks::embed_with(embedder, &embedding_model.context(), &text, &embedding_options.embedding).await?;
            let artifacts = vectors
                .into_iter()
                .zip(transcripts)
                .map(|(vector, value)| nim_ai::types::Artifact {
                    name: "embedding".to_string(),
                    value: nim_ai::types::ArtifactContent::text(&value.text),
                    vector: Some(vector),
                    confidence: value.confidence,
                })
                .collect::<Vec<_>>();

            Ok::<_, nim_error::Diagnostic>(artifacts)
        })?;

        Ok(out)
    }
}
