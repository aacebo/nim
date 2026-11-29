use nim_ai::tasks;
use nim_ai::types::Classification;
use nim_ai::{ClassifyMode, ClassifyOptions, MediaType, models::ModelRef};

#[derive(Debug, Clone)]
pub struct Options {
    pub model: ModelRef,
    pub mode: ClassifyMode,
    pub min_score: f64,
    pub limit: Option<usize>,
    pub labels: Option<Vec<String>>,
    pub multi_label: bool,
    pub hypothesis_template: Option<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            model: super::defaults::classify(),
            mode: ClassifyMode::Whole,
            min_score: 0.2,
            limit: None,
            labels: None,
            multi_label: false,
            hypothesis_template: None,
        }
    }
}

#[tracing::instrument(skip_all, fields(batch_size = input.len()))]
pub async fn run(input: &[&[u8]]) -> nim_error::Result<Vec<Vec<Classification>>> {
    run_with(input, Default::default()).await
}

#[tracing::instrument(skip_all, fields(batch_size = input.len()), err)]
pub async fn run_with(input: &[&[u8]], options: Options) -> nim_error::Result<Vec<Vec<Classification>>> {
    let classify_options = ClassifyOptions {
        mode: options.mode,
        min_score: options.min_score,
        limit: options.limit,
        labels: options.labels.as_deref(),
        multi_label: options.multi_label,
        hypothesis_template: options.hypothesis_template.as_deref().unwrap_or("This example is about {}."),
    };

    classify_options.validate()?;

    if input.is_empty() {
        return Ok(Vec::new());
    }

    let model = nim_models::load(&options.model).await?;
    let capable = model.as_classify().ok_or_else(|| model.cannot("classify"))?;

    if capable.media_type() != MediaType::Text {
        return Err(model.cannot("classify"));
    }

    let mut out = tasks::classify(capable, &model.context(), input, classify_options).await?;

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
