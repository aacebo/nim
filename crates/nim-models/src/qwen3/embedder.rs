use std::sync::{Arc, Mutex};

use nim_ai::{Embed, EmbedMode, EmbedOptions, Model};

use crate::qwen::config::Config;

pub struct Qwen3Embedder {
    max_position_embeddings: usize,
    dimensions: usize,
    model: Arc<Mutex<crate::qwen::model::QwenModel>>,
}

impl Qwen3Embedder {
    pub fn new(config: &Config, weights: &crate::weights::Weights, device: burn::tensor::Device) -> nim_error::Result<Self> {
        if config.use_sliding_window {
            return Err(nim_error::Diagnostic::message("Qwen3 sliding window is unsupported"));
        }

        let model = crate::qwen::model::QwenModel::new_embedding(weights, device, crate::qwen::model::QwenConfig::qwen3(config))?;

        Ok(Self {
            max_position_embeddings: config.max_position_embeddings,
            dimensions: config.hidden_size,
            model: Arc::new(Mutex::new(model)),
        })
    }
}

impl Embed for Qwen3Embedder {
    fn embed<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move { self.embed_with(model, input, &EmbedOptions::default()).await })
    }

    fn embed_with<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: &'a EmbedOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move {
            options.validate()?;
            let dimensions = options.dimensions.unwrap_or(self.dimensions);

            if !(32..=self.dimensions).contains(&dimensions) {
                return Err(nim_error::Diagnostic::message("unsupported embedding dimensions"));
            }

            let text = input
                .iter()
                .map(|bytes| {
                    std::str::from_utf8(bytes)
                        .map(str::to_owned)
                        .map_err(nim_error::Diagnostic::from)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut tokenizer = model.tokenizer()?.clone();
            let network = self.model.clone();
            let max_position_embeddings = self.max_position_embeddings;
            let hidden_size = self.dimensions;
            let options = options.clone();
            let cancellation = crate::qwen::Cancellation::default();
            let cancelled = cancellation.flag.clone();

            let result = tokio::task::spawn_blocking(move || {
                tokenizer.with_padding(None);
                tokenizer
                    .with_truncation(Some(tokenizers::TruncationParams {
                        max_length: max_position_embeddings,
                        ..Default::default()
                    }))
                    .map_err(nim_error::Diagnostic::message)?;
                let mut inputs = Vec::with_capacity(text.len());

                for text in text {
                    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err(nim_error::Diagnostic::message("Qwen embedding cancelled"));
                    }

                    let text = match options.mode {
                        EmbedMode::Raw => text.to_string(),
                        EmbedMode::Query => format!(
                            "Instruct: {}\nQuery: {text}",
                            options
                                .instruction
                                .as_deref()
                                .unwrap_or("Given a web search query, retrieve relevant passages that answer the query")
                        ),
                        EmbedMode::Document => text.to_string(),
                    };
                    let encoding = tokenizer.encode(text, true).map_err(nim_error::Diagnostic::message)?;
                    let ids = encoding.get_ids().to_vec();

                    if ids.is_empty() {
                        return Err(nim_error::Diagnostic::message("embedding input has no tokens"));
                    }

                    inputs.push(ids);
                }

                let mut output = Vec::with_capacity(inputs.len());

                if inputs.is_empty() {
                    return Ok(output);
                }

                let mut start = 0;
                let prefill_chunk = lock_model(&network, &cancelled)?.prefill_chunk_size();
                let max_batch = if prefill_chunk <= 128 { 1 } else { 4 };

                while start < inputs.len() {
                    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err(nim_error::Diagnostic::message("Qwen embedding cancelled"));
                    }

                    let mut end = start + 1;
                    let mut width = inputs[start].len();

                    while end < inputs.len() && end - start < max_batch {
                        let next_width = width.max(inputs[end].len());

                        if next_width * (end - start + 1) > 2048 {
                            break;
                        }

                        width = next_width;
                        end += 1;
                    }

                    let model_guard = lock_model(&network, &cancelled)?;
                    let mut network = model_guard.clone();
                    network.clear_kv_cache();
                    let (hidden, lengths) = if width > 2048 || max_batch == 1 && width > prefill_chunk {
                        let chunk = network.prefill_chunk_size();
                        let hidden = network.forward_token_hidden_chunked_with_cancellation(&inputs[start], chunk, &|| {
                            cancelled.load(std::sync::atomic::Ordering::Relaxed)
                        })?;
                        let length = hidden.dims()[1];
                        (hidden, vec![length])
                    } else {
                        let hidden = network.forward_batch_hidden_with_cancellation(&inputs[start..end], &|| {
                            cancelled.load(std::sync::atomic::Ordering::Relaxed)
                        })?;
                        let lengths = inputs[start..end].iter().map(Vec::len).collect();
                        (hidden, lengths)
                    };
                    network.clear_kv_cache();

                    if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
                        return Err(nim_error::Diagnostic::message("Qwen embedding cancelled"));
                    }

                    for (index, length) in lengths.into_iter().enumerate() {
                        let mut vector = hidden
                            .clone()
                            .slice([index..index + 1, length - 1..length, 0..hidden_size])
                            .try_into_data()
                            .map_err(nim_error::Diagnostic::message)?
                            .try_to_vec::<f32>()
                            .map_err(nim_error::Diagnostic::message)?;
                        vector.truncate(dimensions);
                        let norm = vector.iter().map(|value| value * value).sum::<f32>().sqrt();

                        if !norm.is_finite() || norm == 0.0 {
                            return Err(nim_error::Diagnostic::message("invalid embedding norm"));
                        }

                        for value in &mut vector {
                            *value /= norm;
                        }

                        output.push(vector);
                    }

                    start = end;
                }

                Ok(output)
            })
            .await
            .map_err(nim_error::Diagnostic::message)?;
            drop(cancellation);
            result
        })
    }
}

fn lock_model<'a>(
    model: &'a Mutex<crate::qwen::model::QwenModel>,
    cancelled: &std::sync::atomic::AtomicBool,
) -> nim_error::Result<std::sync::MutexGuard<'a, crate::qwen::model::QwenModel>> {
    loop {
        if cancelled.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(nim_error::Diagnostic::message("Qwen embedding cancelled"));
        }

        match model.try_lock() {
            Ok(model) => return Ok(model),
            Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(std::time::Duration::from_millis(5)),
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(nim_error::Diagnostic::message("Qwen embedding model lock poisoned"));
            }
        }
    }
}
