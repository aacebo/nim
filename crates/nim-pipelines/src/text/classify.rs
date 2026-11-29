use nim_ai::{ClassifyMode, models::ModelRef, types::Classification};

use crate::{TaskOptions, TaskSource, task_run, text::TextPipelines};

#[derive(Debug, Clone)]
pub struct TextClassifyOptions {
    pub model: ModelRef,
    pub mode: ClassifyMode,
    pub min_score: f64,
    pub limit: Option<usize>,
    pub labels: Option<Vec<String>>,
    pub multi_label: bool,
    pub hypothesis: Option<String>,
    pub task: TaskOptions,
}

impl Default for TextClassifyOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer("distilbert-base-uncased-finetuned-sst-2-english")
                .expect("built-in model ids are valid"),
            mode: ClassifyMode::Whole,
            min_score: 0.2,
            limit: None,
            labels: None,
            multi_label: false,
            hypothesis: None,
            task: Default::default(),
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn classify<T>(&self, input: &[T], options: TextClassifyOptions) -> nim_error::Result<Vec<Vec<Classification>>>
    where
        T: AsRef<str>,
    {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "text_classify", &options, {
            let input = input.iter().map(|v| v.as_ref().as_bytes()).collect::<Vec<_>>();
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

            if capable.media_type() != nim_ai::MediaType::Text {
                return Err(model.cannot("classify"));
            }

            let mut out = nim_ai::tasks::classify(capable, &model.context(), &input, classify_options).await?;

            if options.labels.is_none() {
                for classification in out
                    .iter_mut()
                    .flatten()
                    .filter(|classification| classification.name == "entity")
                {
                    classification.label = match classification.label.as_str() {
                        "ORG" => String::from("organization"),
                        "PER" => String::from("person"),
                        "LOC" => String::from("location"),
                        other => other.to_lowercase(),
                    };
                }
            }

            Ok::<_, nim_error::Diagnostic>(out)
        })?;

        Ok(out)
    }
}
