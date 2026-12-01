use nim_ai::{Artifact, ModelId};

use crate::pipelines::text::TextPipelines;

#[derive(Debug, Clone)]
pub struct TextSummarizeOptions {
    pub model: ModelId,
    pub embedding: crate::pipelines::EmbeddingOptions,
    pub beams: Option<usize>,
    pub max_tokens: Option<usize>,
}

impl Default for TextSummarizeOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id(nim_models::qwen2::QUANTIZED_MODEL).expect("built-in model ids are valid"),
            embedding: Default::default(),
            beams: None,
            max_tokens: None,
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn summarize<T>(&self, input: &[T], options: TextSummarizeOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<str>,
    {
        let input = input.iter().map(|v| v.as_ref().as_bytes()).collect::<Vec<_>>();
        let ctx = self.context.load(&options.model).await?;
        let summary_options = nim_ai::SummarizeOptions {
            beams: options.beams,
            max_tokens: options.max_tokens,
        };

        let summaries = nim_ai::tasks::summarize(ctx.model(), &input, summary_options).await?;
        let text = summaries.iter().map(|value| value.text.as_str()).collect::<Vec<_>>();
        let artifacts = ctx
            .pipelines()
            .text()
            .embed(
                &text,
                crate::pipelines::TextEmbedOptions {
                    model: options.embedding.model,
                    embedding: options.embedding.embedding,
                },
            )
            .await?;

        let artifacts = artifacts
            .into_iter()
            .zip(summaries)
            .map(|(mut artifact, value)| {
                artifact.confidence = value.confidence;
                artifact
            })
            .collect::<Vec<_>>();
        Ok(artifacts
            .into_iter()
            .map(|mut artifact| {
                artifact.name = "summary".to_string();
                artifact
            })
            .collect())
    }
}
