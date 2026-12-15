use std::sync::Mutex;

use burn::tensor::{Int, Tensor, TensorData};

use nim_ai::{Model, Summarize, SummarizeOptions, TextOutput};

use super::config::BartConfig;
use super::generate;
use super::model::Bart;

/// BART behind the `Summarize` capability.
///
/// `Bart` itself cannot implement the trait: decoding mutates its KV cache, so it needs
/// `&mut self` while the trait -- being cached as `Arc<dyn Summarize>` and shared across threads --
/// hands out `&self`. The mutex is what reconciles the two, and it lives here rather than in the
/// model so the architecture stays a plain model.
pub struct BartSummarizer {
    model: Mutex<Bart>,
    decoding: generate::BartGenerationConfig,
    max_position_embeddings: usize,
}

impl BartSummarizer {
    pub fn new(config: &BartConfig, weights: &crate::weights::Weights, device: burn::tensor::Device) -> nim_error::Result<Self> {
        Ok(Self {
            model: Mutex::new(Bart::new(weights, config, device)?),
            decoding: generate::BartGenerationConfig::from(config),
            max_position_embeddings: config.max_position_embeddings,
        })
    }

    pub fn beams(mut self, beams: usize) -> Self {
        self.decoding = self.decoding.beams(beams);
        self
    }
}

impl Summarize for BartSummarizer {
    fn summarize<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: SummarizeOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<TextOutput>>> + Send + 'a>> {
        Box::pin(async move {
            options.validate()?;

            let text = input
                .iter()
                .map(|bytes| std::str::from_utf8(bytes).map_err(nim_error::Diagnostic::from))
                .collect::<Result<Vec<_>, _>>()?;
            let mut decoding = self.decoding;

            if let Some(beams) = options.beams {
                decoding = decoding.beams(beams);
            }

            let max_tokens = nim_ai::output_limit("BART", self.max_position_embeddings, 1, options.max_tokens)?;

            decoding = decoding.max_length(max_tokens);
            decoding.min_length = decoding.min_length.min(max_tokens);
            text.iter().map(|text| self.one(model, text, &decoding)).collect()
        })
    }
}

impl BartSummarizer {
    fn one(&self, model: &Model, text: &str, decoding: &generate::BartGenerationConfig) -> nim_error::Result<TextOutput> {
        let encoding = model.encode_one(text)?;
        let ids = encoding.get_ids();

        // The learned positional embeddings only cover `max_position_embeddings`.
        let ids = &ids[..ids.len().min(self.max_position_embeddings)];
        let input = Tensor::<2, Int>::from_data(
            TensorData::new(ids.iter().map(|id| i64::from(*id)).collect(), [1, ids.len()]),
            model.device(),
        );
        let mut network = self
            .model
            .lock()
            .map_err(|_| nim_error::Diagnostic::message("summarization model lock poisoned"))?;

        let (tokens, confidence) = generate::run(&mut network, decoding, input, model.device())?;

        model
            .tokenizer()?
            .decode(&tokens, true)
            .map(|summary| TextOutput {
                text: summary.trim().to_string(),
                confidence,
            })
            .map_err(nim_error::Diagnostic::message)
    }
}
