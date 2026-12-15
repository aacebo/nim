use burn::tensor::activation;

use nim_ai::{Caption, CaptionOptions, MediaType, Model, TextOutput};

use super::config::GitConfig;
use super::model::GitModel;
use super::processor::GitProcessor;

pub struct GitCaptioner {
    model: GitModel,
    processor: GitProcessor,
    config: GitGenerationConfig,
}

#[derive(Clone, Copy)]
struct GitGenerationConfig {
    bos: u32,
    eos: u32,
    max_positions: usize,
}

impl GitCaptioner {
    pub fn new(
        config: GitConfig,
        processor: GitProcessor,
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
    ) -> nim_error::Result<Self> {
        let decoding = GitGenerationConfig {
            bos: config.bos_token_id,
            eos: config.eos_token_id,
            max_positions: config.max_position_embeddings,
        };

        Ok(Self {
            model: GitModel::new(weights, &config, device)?,
            processor,
            config: decoding,
        })
    }

    fn one(&self, model: &Model, bytes: &[u8], beams: usize, max_tokens: usize) -> nim_error::Result<String> {
        let image = self.processor.tensor(bytes, model.device())?;
        let visual = self.model.vision(image)?;
        let limit = nim_ai::output_limit("GIT", self.config.max_positions, 1, Some(max_tokens))?;
        let beams = beams.max(1);
        let mut live = vec![(0f64, vec![self.config.bos])];
        let mut done = Vec::new();

        for _ in 0..limit {
            let mut candidates = Vec::new();

            for (score, tokens) in &live {
                let logits = self.model.logits(&visual, tokens)?;
                let probabilities = activation::log_softmax(logits, 1)
                    .try_into_data()
                    .map_err(nim_error::Diagnostic::message)?
                    .try_to_vec::<f32>()
                    .map_err(nim_error::Diagnostic::message)?;

                if probabilities.iter().any(|value| value.is_nan() || *value == f32::INFINITY) {
                    return Err(nim_error::Diagnostic::message("invalid GIT generation logits"));
                }

                for (token, probability) in probabilities.iter().enumerate().filter(|(_, value)| value.is_finite()) {
                    candidates.push((*score + *probability as f64, tokens.clone(), token as u32));
                }
            }

            if candidates.is_empty() {
                if done.is_empty() {
                    return Err(nim_error::Diagnostic::message("GIT generation has no valid candidates"));
                }

                break;
            }

            candidates.sort_by(|a, b| b.0.total_cmp(&a.0));
            live.clear();

            for (score, mut tokens, token) in candidates
                .into_iter()
                .take(if beams == 1 { 1 } else { beams.saturating_mul(2) })
            {
                tokens.push(token);

                if token == self.config.eos {
                    done.push((score, tokens));
                } else if live.len() < beams {
                    live.push((score, tokens));
                }

                if live.len() >= beams && done.len() >= beams {
                    break;
                }
            }

            if live.is_empty() || done.iter().any(|(score, _)| live.iter().all(|(other, _)| score >= other)) {
                break;
            }
        }

        done.extend(live);
        done.sort_by(|a, b| b.0.total_cmp(&a.0));
        let tokens = done.into_iter().next().map(|(_, tokens)| tokens).unwrap_or_default();

        model
            .tokenizer()?
            .decode(&tokens, true)
            .map(|text| text.trim().to_string())
            .map_err(nim_error::Diagnostic::message)
    }
}

impl Caption for GitCaptioner {
    fn caption<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: CaptionOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<TextOutput>>> + Send + 'a>> {
        Box::pin(async move {
            if options.media_type != MediaType::Image {
                return Err(model.error(format!(
                    "unsupported media type: expected Image, got {:?}",
                    options.media_type
                )));
            }

            options.validate()?;

            let beams = options.beams;
            let max_tokens = options.max_tokens;
            input
                .iter()
                .map(|image| {
                    self.one(
                        model,
                        image,
                        beams.unwrap_or(1),
                        max_tokens.unwrap_or(crate::DEFAULT_MAX_TOKENS),
                    )
                })
                .map(|result| result.map(|text| TextOutput { text, confidence: None }))
                .collect()
        })
    }
}
