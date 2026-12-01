use nim_ai::{Artifact, ModelId};

use crate::pipelines::images::ImagePipelines;

#[derive(Debug, Clone)]
pub struct ImageCaptionsOptions {
    pub model: ModelId,
    pub embedding: crate::pipelines::EmbeddingOptions,
    pub beams: Option<usize>,
    pub max_tokens: Option<usize>,
}

impl Default for ImageCaptionsOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id("microsoft/git-base").expect("built-in model ids are valid"),
            embedding: Default::default(),
            beams: None,
            max_tokens: None,
        }
    }
}

impl<'a> ImagePipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn captions<T>(&self, input: &[T], options: ImageCaptionsOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<[u8]>,
    {
        let input = input.iter().map(|v| v.as_ref()).collect::<Vec<_>>();
        let ctx = self.context.load(&options.model).await?;
        let caption_options = nim_ai::CaptionOptions {
            media_type: nim_ai::MediaType::Image,
            beams: options.beams,
            max_tokens: options.max_tokens,
        };

        let captions = nim_ai::tasks::caption(ctx.model(), &input, caption_options).await?;
        let text = captions.iter().map(|value| value.text.as_str()).collect::<Vec<_>>();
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
            .zip(captions)
            .map(|(mut artifact, value)| {
                artifact.confidence = value.confidence;
                artifact
            })
            .collect::<Vec<_>>();
        Ok(artifacts)
    }
}
