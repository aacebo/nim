use nim_ai::{models::ModelRef, types::Artifact};

use crate::{TaskOptions, TaskSource, task_run, text::TextPipelines};

#[derive(Debug, Clone)]
pub struct TextSummarizeOptions {
    pub model: ModelRef,
    pub embedding: crate::EmbeddingOptions,
    pub beams: Option<usize>,
    pub max_tokens: Option<usize>,
    pub task: TaskOptions,
}

impl Default for TextSummarizeOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer(nim_models::qwen2::QUANTIZED_MODEL).expect("built-in model ids are valid"),
            embedding: Default::default(),
            beams: None,
            max_tokens: None,
            task: Default::default(),
        }
    }
}

impl<'a> TextPipelines<'a> {
    pub async fn summarize<T>(&self, input: &[T], options: TextSummarizeOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<str>,
    {
        let model = crate::models::assert(&self._services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "text_summarize", &options, {
            let input = input.iter().map(|v| v.as_ref().as_bytes()).collect::<Vec<_>>();
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_summarize().ok_or_else(|| model.cannot("summarize"))?;
            let summary_options = nim_ai::SummarizeOptions {
                beams: options.beams,
                max_tokens: options.max_tokens,
            };

            let summaries = nim_ai::tasks::summarize(capable, &model.context(), &input, summary_options).await?;
            let embedding_options = options.embedding;
            let embedding_model = nim_models::load(&embedding_options.model).await?;
            let embedder = embedding_model.as_embed().ok_or_else(|| embedding_model.cannot("embed"))?;
            let text = summaries.iter().map(|value| value.text.as_bytes()).collect::<Vec<_>>();
            let vectors =
                nim_ai::tasks::embed_with(embedder, &embedding_model.context(), &text, &embedding_options.embedding).await?;
            let artifacts = vectors
                .into_iter()
                .zip(summaries)
                .map(|(vector, value)| nim_ai::types::Artifact {
                    name: "embedding".to_string(),
                    value: nim_ai::types::ArtifactContent::text(&value.text),
                    vector: Some(vector),
                    confidence: value.confidence,
                })
                .collect::<Vec<_>>();

            Ok::<_, nim_error::Diagnostic>(
                artifacts
                    .into_iter()
                    .map(|mut artifact| {
                        artifact.name = "summary".to_string();
                        artifact
                    })
                    .collect(),
            )
        })?;

        Ok(out)
    }
}
