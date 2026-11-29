use nim_ai::{
    SplitOptions,
    models::ModelRef,
    types::{TextOutput, Word},
};

use crate::{TaskOptions, TaskSource, task_run, text::TextPipelines};

#[derive(Debug, Clone)]
pub struct TextSplitOptions {
    pub model: ModelRef,
    pub split: SplitOptions,
    pub task: TaskOptions,
}

impl Default for TextSplitOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer("mirth/chonky_distilbert_base_uncased_1").expect("built-in model ids are valid"),
            split: Default::default(),
            task: Default::default(),
        }
    }
}

impl<'a> TextPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn split(&self, input: &str, options: TextSplitOptions) -> nim_error::Result<Vec<TextOutput>> {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "text_split", &options, {
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_split().ok_or_else(|| model.cannot("split"))?;
            capable.split(&model.context(), input, options.split).await
        })?;

        Ok(out)
    }

    #[tracing::instrument(skip(self, input))]
    pub async fn split_delimited(&self, input: &str, options: TextSplitOptions) -> nim_error::Result<Vec<Word>> {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "text_split_delimited", &options, {
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_split().ok_or_else(|| model.cannot("split"))?;
            capable.split_delimited(&model.context(), input, options.split).await
        })?;

        Ok(out)
    }
}
