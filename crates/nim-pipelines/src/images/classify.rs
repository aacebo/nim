use nim_ai::{ClassifyMode, models::ModelRef, types::Classification};

use crate::{TaskOptions, TaskSource, images::ImagePipelines, task_run};

#[derive(Debug, Clone)]
pub struct ImageClassifyOptions {
    pub model: ModelRef,
    pub mode: ClassifyMode,
    pub min_score: f64,
    pub limit: Option<usize>,
    pub labels: Option<Vec<String>>,
    pub multi_label: bool,
    pub hypothesis: Option<String>,
    pub task: TaskOptions,
}

impl Default for ImageClassifyOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer("google/mobilenet_v2_1.0_224").expect("built-in model ids are valid"),
            mode: ClassifyMode::Whole,
            min_score: 0.0,
            limit: Some(5),
            labels: None,
            multi_label: false,
            hypothesis: None,
            task: Default::default(),
        }
    }
}

impl<'a> ImagePipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn classify<T>(&self, input: &[T], options: ImageClassifyOptions) -> nim_error::Result<Vec<Vec<Classification>>>
    where
        T: AsRef<[u8]>,
    {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "images_classify", &options, {
            let input = input.iter().map(|v| v.as_ref()).collect::<Vec<_>>();
            let classify_options = nim_ai::ClassifyOptions {
                mode: options.mode,
                min_score: options.min_score,
                limit: options.limit,
                labels: options.labels.as_deref(),
                multi_label: options.multi_label,
                hypothesis_template: options.hypothesis.as_deref().unwrap_or("This example is about {}."),
            };

            classify_options.validate()?;

            if input.is_empty() {
                return Ok(Vec::new());
            }

            let model = nim_models::load(&options.model).await?;
            let capable = model.as_classify().ok_or_else(|| model.cannot("classify"))?;

            if capable.media_type() != nim_ai::MediaType::Image {
                return Err(model.cannot("classify"));
            }

            let out = nim_ai::tasks::classify(capable, &model.context(), &input, classify_options).await?;
            Ok::<_, nim_error::Diagnostic>(out)
        })?;

        Ok(out)
    }
}
