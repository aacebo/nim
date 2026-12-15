use burn::tensor::{Tensor, activation};

use nim_ai::{Caption, CaptionOptions, MediaType, Model, TextOutput};

use super::config::AudioCapConfig;
use super::model::AudioCapModel;

const BOS: u32 = 1;
const EOS: u32 = 2;

pub struct AudioCapCaptioner {
    model: AudioCapModel,
    config: AudioCapConfig,
}

impl AudioCapCaptioner {
    pub fn new(
        config: AudioCapConfig,
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
    ) -> nim_error::Result<Self> {
        Ok(Self {
            model: AudioCapModel::new(weights, &config, device)?,
            config,
        })
    }

    fn one(&self, model: &Model, bytes: &[u8], beams: usize, max_tokens: usize) -> nim_error::Result<String> {
        let chunks = self.model.chunks(bytes, &self.config)?;
        let mut captions = Vec::with_capacity(chunks.len());
        let mut remaining = max_tokens;

        for chunk in chunks {
            if remaining == 0 {
                break;
            }

            let audio = self.model.encode(chunk)?;
            let (caption, used) = self.decode(model, &audio, beams, remaining)?;
            remaining -= used;
            captions.push(caption);
        }

        captions.retain(|caption| !caption.is_empty());
        Ok(captions.join(" "))
    }

    fn decode(&self, model: &Model, audio: &Tensor<3>, beams: usize, max_tokens: usize) -> nim_error::Result<(String, usize)> {
        let mut live = vec![(0f64, vec![BOS])];
        let mut done = Vec::new();

        while live.iter().any(|(_, tokens)| tokens.len() - 1 < max_tokens) {
            let mut candidates = Vec::new();

            for (score, tokens) in &live {
                let probabilities = activation::log_softmax(self.model.logits(audio, tokens)?, 1)
                    .try_into_data()
                    .map_err(nim_error::Diagnostic::message)?
                    .try_to_vec::<f32>()
                    .map_err(nim_error::Diagnostic::message)?;

                if probabilities.iter().any(|value| value.is_nan() || *value == f32::INFINITY) {
                    return Err(nim_error::Diagnostic::message("invalid AudioCap generation logits"));
                }

                let mut next: Vec<_> = probabilities
                    .iter()
                    .enumerate()
                    .filter(|(_, value)| value.is_finite())
                    .collect();

                next.sort_by(|(_, left), (_, right)| right.total_cmp(left));

                for (token, probability) in next.into_iter().take(beams) {
                    candidates.push((*score + *probability as f64, tokens.clone(), token as u32));
                }
            }

            if candidates.is_empty() {
                if done.is_empty() {
                    return Err(nim_error::Diagnostic::message("AudioCap generation has no valid candidates"));
                }

                break;
            }

            candidates.sort_by(|left, right| right.0.total_cmp(&left.0));
            live.clear();

            for (score, mut tokens, token) in candidates {
                tokens.push(token);

                if token == EOS || tokens.len() > max_tokens {
                    done.push((score, tokens));
                } else if live.len() < beams {
                    live.push((score, tokens));
                }
            }

            if done.len() >= beams {
                let mut scores = done.iter().map(|(score, _)| *score).collect::<Vec<_>>();

                scores.sort_by(|left, right| right.total_cmp(left));

                if live.iter().all(|(score, _)| *score <= scores[beams - 1]) {
                    break;
                }
            }
        }

        done.extend(live);
        done.sort_by(|left, right| right.0.total_cmp(&left.0));
        let tokens = done.into_iter().next().map(|(_, tokens)| tokens).unwrap_or_default();
        let used = tokens.len().saturating_sub(1);
        let caption = model
            .tokenizer()?
            .decode(&tokens, true)
            .map_err(nim_error::Diagnostic::message)?;

        Ok((caption.trim().to_string(), used))
    }
}

impl Caption for AudioCapCaptioner {
    fn caption<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: CaptionOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<TextOutput>>> + Send + 'a>> {
        Box::pin(async move {
            if options.media_type != MediaType::Audio {
                return Err(model.error(format!(
                    "unsupported media type: expected Audio, got {:?}",
                    options.media_type
                )));
            }

            options.validate()?;

            let beams = options.beams;
            let max_tokens = options.max_tokens;
            let beams = beams.unwrap_or(3).max(1);
            let max_tokens = max_tokens.unwrap_or(crate::DEFAULT_MAX_TOKENS);
            input
                .iter()
                .map(|bytes| self.one(model, bytes, beams, max_tokens))
                .map(|result| result.map(|text| TextOutput { text, confidence: None }))
                .collect()
        })
    }
}
