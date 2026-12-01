use nim_ai::{Classification, ClassifyMode, ModelId};

use crate::pipelines::text::TextPipelines;

#[derive(Debug, Clone)]
pub struct TextClassifyOptions {
    pub model: ModelId,
    pub mode: ClassifyMode,
    pub min_score: f64,
    pub limit: Option<usize>,
    pub labels: Option<Vec<String>>,
    pub multi_label: bool,
    pub hypothesis: Option<String>,
}

impl Default for TextClassifyOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id("distilbert-base-uncased-finetuned-sst-2-english").expect("built-in model ids are valid"),
            mode: ClassifyMode::Whole,
            min_score: 0.2,
            limit: None,
            labels: None,
            multi_label: false,
            hypothesis: None,
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn classify<T>(&self, input: &[T], options: TextClassifyOptions) -> nim_error::Result<Vec<Vec<Classification>>>
    where
        T: AsRef<str>,
    {
        let ctx = self.context.load(&options.model).await?;
        let input = input.iter().map(|v| v.as_ref().as_bytes()).collect::<Vec<_>>();
        let classify_options = nim_ai::ClassifyOptions {
            media_type: nim_ai::MediaType::Text,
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

        let mut out = nim_ai::tasks::classify(ctx.model(), &input, classify_options).await?;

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

        Ok(out)
    }
}
