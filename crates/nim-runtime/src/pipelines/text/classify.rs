use nim_ai::{Classification, ClassifyMode, ModelId};

use crate::pipelines::text::TextPipelines;

#[derive(Debug, Clone)]
pub struct TextClassifyOptions {
    pub model: ModelId,
    pub mode: ClassifyMode,
    pub groups: Vec<LabelGroup>,
}

impl Default for TextClassifyOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id("distilbert-base-uncased-finetuned-sst-2-english").expect("built-in model ids are valid"),
            mode: ClassifyMode::Whole,
            groups: vec![LabelGroup::default()],
        }
    }
}

#[derive(Debug, Clone)]
pub struct LabelGroup {
    pub limit: Option<usize>,
    pub labels: Option<Vec<String>>,
    pub min_score: f64,
    pub multi_label: bool,
    pub hypothesis: Option<String>,
}

impl Default for LabelGroup {
    fn default() -> Self {
        Self {
            limit: None,
            labels: None,
            min_score: 0.2,
            multi_label: false,
            hypothesis: None,
        }
    }
}

impl TextPipelines {
    #[tracing::instrument(skip(self, input))]
    pub async fn classify<T>(&self, input: &[T], options: TextClassifyOptions) -> nim_error::Result<Vec<Vec<Classification>>>
    where
        T: AsRef<str>,
    {
        let ctx = self.context.load(&options.model).await?;
        let input = input.iter().map(|v| v.as_ref().as_bytes()).collect::<Vec<_>>();
        let mut out = vec![Vec::new(); input.len()];

        for group in &options.groups {
            let classify_options = nim_ai::ClassifyOptions {
                media_type: nim_ai::MediaType::Text,
                mode: options.mode,
                min_score: group.min_score,
                limit: group.limit,
                labels: group.labels.clone(),
                multi_label: group.multi_label,
                hypothesis_template: group.hypothesis.clone().unwrap_or("This example is about {}.".into()),
            };

            classify_options.validate()?;

            if input.is_empty() {
                return Ok(Vec::new());
            }

            let mut classifications = nim_ai::tasks::classify(ctx.model(), &input, classify_options).await?;

            if group.labels.is_none() {
                for classification in classifications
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

            for (out, classifications) in out.iter_mut().zip(classifications) {
                out.extend(classifications);
            }
        }

        Ok(out)
    }
}
