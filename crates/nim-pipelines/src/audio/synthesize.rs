use nim_ai::{SynthesizeOptions, models::ModelRef};

use crate::{TaskOptions, TaskSource, audio::AudioPipelines, task_run};

#[derive(Debug, Clone)]
pub struct AudioSynthesizeOptions {
    pub model: ModelRef,
    pub synthesize: SynthesizeOptions,
    pub task: TaskOptions,
}

impl Default for AudioSynthesizeOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::models::refer(nim_models::parler::MODEL).expect("built-in model ids are valid"),
            synthesize: Default::default(),
            task: Default::default(),
        }
    }
}

impl<'a> AudioPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn synthesize<T>(&self, input: &[T], options: AudioSynthesizeOptions) -> nim_error::Result<Vec<u8>>
    where
        T: AsRef<str>,
    {
        let model = crate::models::assert(&self.services, &options.model).await?;
        let mut options = options;

        if !options.task.sources.contains(&TaskSource::Model(model.id)) {
            options.task.sources.push(TaskSource::Model(model.id));
        }

        let out = task_run!(self, "audio_synthesize", &options, {
            let input = input.iter().map(|value| value.as_ref()).collect::<Vec<_>>();
            options.synthesize.validate()?;
            let model = nim_models::load(&options.model).await?;
            let capable = model.as_synthesize().ok_or_else(|| model.cannot("synthesize"))?;
            capable.synthesize(&model.context(), &input, options.synthesize).await
        })?;

        Ok(out)
    }
}
