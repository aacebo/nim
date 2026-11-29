use nim_ai::{EmbedOptions, models::ModelRef, types::Artifact};

use crate::{TaskOptions, TaskSource, task_run, text::TextPipelines};

#[derive(Debug, Clone)]
pub struct EmbeddingOptions {
    pub model: ModelRef,
    pub embedding: EmbedOptions,
}

impl Default for EmbeddingOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer("sentence-transformers/all-MiniLM-L6-v2").expect("built-in model ids are valid"),
            embedding: Default::default(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TextEmbedOptions {
    pub model: ModelRef,
    pub embedding: EmbedOptions,
    pub task: TaskOptions,
}

impl Default for TextEmbedOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer("sentence-transformers/all-MiniLM-L6-v2").expect("built-in model ids are valid"),
            embedding: Default::default(),
            task: Default::default(),
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn embed<T>(&self, input: &[T], options: TextEmbedOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<str>,
    {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "text_embeddings", &options, {
            let input = input.iter().map(|v| v.as_ref().as_bytes()).collect::<Vec<_>>();
            let text = input
                .iter()
                .map(|bytes| std::str::from_utf8(bytes).map_err(nim_error::Diagnostic::from))
                .collect::<Result<Vec<_>, _>>()?;
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_embed().ok_or_else(|| model.cannot("embed"))?;
            let vectors = nim_ai::tasks::embed_with(capable, &model.context(), &input, &options.embedding).await?;
            let artifacts = vectors
                .into_iter()
                .zip(text)
                .map(|(vector, text)| Artifact {
                    name: "embedding".to_string(),
                    value: nim_ai::types::ArtifactContent::text(text),
                    vector: Some(vector),
                    confidence: None,
                })
                .collect();

            Ok::<_, nim_error::Diagnostic>(artifacts)
        })?;

        Ok(out)
    }
}
