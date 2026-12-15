mod config;
mod constraints;

use burn::tensor::{Device, Int, Tensor, TensorData, activation};
pub use config::BartGenerationConfig;

use crate::bart::Bart;

pub fn run(
    model: &mut Bart,
    config: &BartGenerationConfig,
    input: Tensor<2, Int>,
    device: &Device,
) -> nim_error::Result<(Vec<u32>, Option<f64>)> {
    let beams = config.beams;

    model.reset_kv_cache();

    let result = (|| {
        if beams == 0 || config.max_length == 0 || config.min_length > config.max_length || !config.length_penalty.is_finite() {
            return Err(nim_error::Diagnostic::message("invalid BART generation configuration"));
        }

        let encoder_xs = model.encode(input)?;
        let mut encoder_xs = encoder_xs.repeat_dim(0, beams);

        let mut sequences: Vec<Vec<u32>> = vec![vec![config.decoder_start_token_id]; beams];
        let mut scores: Vec<f64> = (0..beams).map(|i| if i == 0 { 0.0 } else { f64::NEG_INFINITY }).collect();
        let mut likelihoods = vec![(0.0, 0usize); beams];
        let mut hypotheses: Vec<(f64, Vec<u32>, (f64, usize))> = Vec::new();
        let mut tokens = vec![config.decoder_start_token_id; beams];

        for past_kv_len in 0..config.max_length {
            let input = Tensor::<2, Int>::from_data(
                TensorData::new(tokens.iter().map(|id| i64::from(*id)).collect(), [tokens.len(), 1]),
                device,
            );
            let logits = model.decode(input, encoder_xs.clone(), past_kv_len)?;
            let [batch, _, vocab] = logits.dims();

            if vocab == 0
                || config.eos_token_id as usize >= vocab
                || config.decoder_start_token_id as usize >= vocab
                || config.forced_bos_token_id.is_some_and(|id| id as usize >= vocab)
                || config.forced_eos_token_id.is_some_and(|id| id as usize >= vocab)
            {
                return Err(nim_error::Diagnostic::message("invalid BART generation token configuration"));
            }

            let logits = logits.reshape([batch, vocab]);
            let values = activation::log_softmax(logits, 1)
                .try_into_data()
                .map_err(nim_error::Diagnostic::message)?
                .try_to_vec::<f32>()
                .map_err(nim_error::Diagnostic::message)?;

            if values.iter().any(|value| value.is_nan() || *value == f32::INFINITY) {
                return Err(nim_error::Diagnostic::message("invalid BART generation logits"));
            }

            let probabilities = values.chunks_exact(vocab).map(|row| row.to_vec()).collect::<Vec<_>>();
            let mut log_probs = probabilities.clone();
            let generated = sequences[0].len() - 1;
            let forced = (generated == 0 && config.forced_bos_token_id.is_some())
                || (generated + 1 >= config.max_length && config.forced_eos_token_id.is_some());

            for (beam, row) in log_probs.iter_mut().enumerate() {
                constraints::apply(row, config, &sequences[beam], generated);
            }

            let mut candidates: Vec<(f64, usize, u32)> = Vec::new();

            for (beam, row) in log_probs.iter().enumerate() {
                if scores[beam].is_infinite() && scores[beam] < 0.0 {
                    continue;
                }

                for (token, log_prob) in row.iter().enumerate() {
                    if log_prob.is_finite() {
                        candidates.push((scores[beam] + *log_prob as f64, beam, token as u32));
                    }
                }
            }

            if candidates.is_empty() {
                if hypotheses.is_empty() {
                    return Err(nim_error::Diagnostic::message("BART generation has no valid candidates"));
                }

                break;
            }

            // Only the top 2*beams matter (2x so beams finishing on EOS still leave `beams` live
            // continuations). Partition rather than sort all beams*vocab candidates.
            let wanted = beams.saturating_mul(2).min(candidates.len());
            candidates.select_nth_unstable_by(wanted - 1, |a, b| b.0.total_cmp(&a.0));
            candidates.truncate(wanted);
            candidates.sort_by(|a, b| b.0.total_cmp(&a.0));

            let mut next: Vec<(f64, usize, u32)> = Vec::with_capacity(beams);

            for (score, beam, token) in candidates {
                if token == config.eos_token_id {
                    let mut sequence = sequences[beam].clone();
                    sequence.push(token);
                    let mut likelihood = likelihoods[beam];

                    if !forced {
                        likelihood.0 += probabilities[beam][token as usize] as f64;
                        likelihood.1 += 1;
                    }

                    hypotheses.push((normalize(score, &sequence, config), sequence, likelihood));
                    continue;
                }

                next.push((score, beam, token));

                if next.len() == beams {
                    break;
                }
            }

            if next.is_empty() || hypotheses.len() >= beams {
                break;
            }

            // Follow the surviving beams. Skipping this makes a beam read whichever history
            // happens to sit in its slot.
            let order: Vec<u32> = next.iter().map(|(_, beam, _)| *beam as u32).collect();
            model.reorder_kv_cache(&order)?;
            let indices = Tensor::<1, Int>::from_data(
                TensorData::new(order.iter().map(|index| i64::from(*index)).collect(), [order.len()]),
                device,
            );
            encoder_xs = encoder_xs.select(0, indices);
            let previous = sequences.clone();
            let previous_likelihoods = likelihoods.clone();

            sequences.clear();
            likelihoods.clear();
            scores.clear();
            tokens.clear();

            for (score, beam, token) in &next {
                let mut sequence = previous[*beam].clone();
                sequence.push(*token);

                let mut likelihood = previous_likelihoods[*beam];

                if !forced {
                    likelihood.0 += probabilities[*beam][*token as usize] as f64;
                    likelihood.1 += 1;
                }

                likelihoods.push(likelihood);
                sequences.push(sequence);
                scores.push(*score);
                tokens.push(*token);
            }
        }

        if hypotheses.is_empty() {
            let best = scores
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.total_cmp(b))
                .map(|(index, _)| index)
                .unwrap_or(0);

            return Ok((sequences.swap_remove(best), confidence(likelihoods[best])));
        }

        hypotheses.sort_by(|a, b| b.0.total_cmp(&a.0));
        let (_, tokens, likelihood) = hypotheses.swap_remove(0);
        Ok((tokens, confidence(likelihood)))
    })();

    model.reset_kv_cache();
    result
}

/// HuggingFace's length penalty: `score / len^penalty`. Applied when a hypothesis completes,
/// never to the running beam scores.
fn normalize(score: f64, sequence: &[u32], config: &BartGenerationConfig) -> f64 {
    score / (sequence.len() as f64).powf(config.length_penalty)
}

fn confidence((sum, count): (f64, usize)) -> Option<f64> {
    if count == 0 {
        return None;
    }

    let confidence = (sum / count as f64).exp();
    confidence.is_finite().then(|| confidence.clamp(0.0, 1.0))
}
