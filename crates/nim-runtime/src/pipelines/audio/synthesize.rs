use nim_ai::{ModelId, SynthesizeOptions};

use crate::pipelines::audio::AudioPipelines;

#[derive(Debug, Clone)]
pub struct AudioSynthesizeOptions {
    pub model: ModelId,
    pub synthesize: SynthesizeOptions,
}

impl Default for AudioSynthesizeOptions {
    fn default() -> Self {
        Self {
            model: nim_ai::id(nim_models::parler::MODEL).expect("built-in model ids are valid"),
            synthesize: Default::default(),
        }
    }
}

impl<'a> AudioPipelines<'a> {
    #[tracing::instrument(skip(self, input))]
    pub async fn synthesize<T>(&self, input: &[T], options: AudioSynthesizeOptions) -> nim_error::Result<Vec<u8>>
    where
        T: AsRef<str>,
    {
        let input = input.iter().map(|value| value.as_ref()).collect::<Vec<_>>();
        options.synthesize.validate()?;
        let ctx = self.context.load(&options.model).await?;
        let capable = ctx.model().try_synthesize()?;
        capable.synthesize(ctx.model(), &input, options.synthesize).await
    }
}
