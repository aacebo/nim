use nim_ai::{Artifact, EmbedOptions, ModelId};

use crate::pipelines::text::TextPipelines;

#[derive(Debug, Clone)]
pub struct EmbeddingOptions {
    pub model: ModelId,
    pub embedding: EmbedOptions,
}

impl Default for EmbeddingOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id("sentence-transformers/all-MiniLM-L6-v2").expect("built-in model ids are valid"),
            embedding: Default::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TextEmbedOptions {
    pub model: ModelId,
    pub embedding: EmbedOptions,
}

impl Default for TextEmbedOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id("sentence-transformers/all-MiniLM-L6-v2").expect("built-in model ids are valid"),
            embedding: Default::default(),
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn embed<T>(&self, input: &[T], options: TextEmbedOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<str>,
    {
        let input = input.iter().map(|v| v.as_ref().as_bytes()).collect::<Vec<_>>();
        let text = input
            .iter()
            .map(|bytes| std::str::from_utf8(bytes).map_err(nim_error::Diagnostic::from))
            .collect::<Result<Vec<_>, _>>()?;
        let ctx = self.context.load(&options.model).await?;
        let vectors = nim_ai::tasks::embed_with(ctx.model(), &input, &options.embedding).await?;
        let artifacts = vectors
            .into_iter()
            .zip(text)
            .map(|(vector, text)| Artifact {
                name: "embedding".to_string(),
                value: nim_ai::ArtifactContent::text(text),
                vector: Some(vector),
                confidence: None,
            })
            .collect();
        Ok(artifacts)
    }
}
