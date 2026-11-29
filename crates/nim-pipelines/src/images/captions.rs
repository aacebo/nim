use nim_ai::{models::ModelRef, types::Artifact};

use crate::{TaskOptions, TaskSource, images::ImagePipelines, task_run};

#[derive(Debug, Clone)]
pub struct ImageCaptionsOptions {
    pub model: ModelRef,
    pub embedding: crate::EmbeddingOptions,
    pub beams: Option<usize>,
    pub max_tokens: Option<usize>,
    pub task: TaskOptions,
}

impl Default for ImageCaptionsOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer("microsoft/git-base").expect("built-in model ids are valid"),
            embedding: Default::default(),
            beams: None,
            max_tokens: None,
            task: Default::default(),
        }
    }
}

impl<'a> ImagePipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn captions<T>(&self, input: &[T], options: ImageCaptionsOptions) -> nim_error::Result<Vec<Artifact>>
    where
        T: AsRef<[u8]>,
    {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "images_captions", &options, |task| {
            let input = input.iter().map(|v| v.as_ref()).collect::<Vec<_>>();
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_caption().ok_or_else(|| model.cannot("caption"))?;

            if capable.media_type() != nim_ai::MediaType::Image {
                return Err(model.cannot("caption"));
            }

            let caption_options = nim_ai::CaptionOptions {
                beams: options.beams,
                max_tokens: options.max_tokens,
            };

            let captions = nim_ai::tasks::caption(capable, &model.context(), &input, caption_options).await?;

            let text = captions.iter().map(|value| value.text.as_str()).collect::<Vec<_>>();
            let artifacts = self
                .text
                .embed(
                    &text,
                    crate::TextEmbedOptions {
                        model: options.embedding.model,
                        embedding: options.embedding.embedding,
                        task: TaskOptions {
                            parent_id: Some(task.id),
                            sources: options.task.sources.clone(),
                        },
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

            Ok::<_, nim_error::Diagnostic>(artifacts)
        })?;

        Ok(out)
    }
}
