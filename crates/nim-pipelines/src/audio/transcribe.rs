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
    #[tracing::instrument(skip(self, input))]
    pub async fn transcribe<T>(&self, input: &[T], options: AudioTranscribeOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<[u8]>,
    {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "audio_transcribe", &options, |task| {
            let input = input.iter().map(|v| v.as_ref()).collect::<Vec<_>>();
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_transcribe().ok_or_else(|| model.cannot("transcribe"))?;
            let transcript_options = nim_ai::TranscribeOptions {
                beams: options.beams,
                max_tokens: options.max_tokens,
                language: options.language.as_deref(),
            };

            let transcripts = nim_ai::tasks::transcribe(capable, &model.context(), &input, transcript_options).await?;

            let text = transcripts.iter().map(|value| value.text.as_str()).collect::<Vec<_>>();
            let artifacts = self
                .text
                .embed(
                    &text,
                    crate::TextEmbedOptions {
                        task: TaskOptions {
                            parent_id: Some(task.id),
                            sources: options.task.sources.clone(),
                        },
                        ..Default::default()
                    },
                )
                .await?;

            let artifacts = artifacts
                .into_iter()
                .zip(transcripts)
                .map(|(mut artifact, value)| {
                    artifact.confidence = value.confidence;
                    artifact
                })
                .collect::<Vec<_>>();

            Ok::<_, nim_error::Diagnostic>(artifacts)
        })?;

        Ok(out)
    }
}
