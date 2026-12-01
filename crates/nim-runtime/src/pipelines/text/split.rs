use nim_ai::{ModelId, SplitOptions, TextOutput, Word};

use crate::pipelines::text::TextPipelines;

#[derive(Debug, Clone)]
pub struct TextSplitOptions {
    pub model: ModelId,
    pub split: SplitOptions,
}

impl Default for TextSplitOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id("mirth/chonky_distilbert_base_uncased_1").expect("built-in model ids are valid"),
            split: Default::default(),
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn split(&self, input: &str, options: TextSplitOptions) -> nim_error::Result<Vec<TextOutput>> {
        let ctx = self.context.load(&options.model).await?;
        let capable = ctx.model().try_split()?;
        capable.split(ctx.model(), input, options.split).await
    }

    #[tracing::instrument(skip(self, input))]
    pub async fn split_delimited(&self, input: &str, options: TextSplitOptions) -> nim_error::Result<Vec<Word>> {
        let ctx = self.context.load(&options.model).await?;
        let capable = ctx.model().try_split()?;
        capable.split_delimited(ctx.model(), input, options.split).await
    }
}
