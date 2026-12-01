use nim_ai::{Classification, ClassifyMode, ModelId};

use crate::pipelines::images::ImagePipelines;

#[derive(Debug, Clone)]
pub struct ImageClassifyOptions {
    pub model: ModelId,
    pub mode: ClassifyMode,
    pub min_score: f64,
    pub limit: Option<usize>,
    pub labels: Option<Vec<String>>,
    pub multi_label: bool,
    pub hypothesis: Option<String>,
}

impl Default for ImageClassifyOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id("google/mobilenet_v2_1.0_224").expect("built-in model ids are valid"),
            mode: ClassifyMode::Whole,
            min_score: 0.0,
            limit: Some(5),
            labels: None,
            multi_label: false,
            hypothesis: None,
        }
    }
}

impl<'a> ImagePipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn classify<T>(&self, input: &[T], options: ImageClassifyOptions) -> nim_error::Result<Vec<Vec<Classification>>>
    where
        T: AsRef<[u8]>,
    {
        let ctx = self.context.load(&options.model).await?;
        let input = input.iter().map(|v| v.as_ref()).collect::<Vec<_>>();
        let classify_options = nim_ai::ClassifyOptions {
            media_type: nim_ai::MediaType::Image,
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

        let out = nim_ai::tasks::classify(ctx.model(), &input, classify_options).await?;
        Ok(out)
    }
}
