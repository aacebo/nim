use std::sync::Mutex;

use burn::tensor::{Int, Tensor, TensorData};
use tokenizers::{TruncationParams, TruncationStrategy};

use nim_ai::{
    Classification, Classify, ClassifyMode, ClassifyOptions, Forward, MediaType, Model, Offset, Span,
    tasks::zero_shot::{self, softmax},
};

use super::config::BartConfig;
use super::model::{BartClassifierHead, BartDecoder, BartEncoder, token_name};

pub struct BartZeroShotClassifier {
    model: Mutex<(BartEncoder, BartDecoder)>,
    head: BartClassifierHead,
    device: burn::tensor::Device,
    labels: Vec<String>,
    entailment: usize,
    contradiction: usize,
    eos_token_id: u32,
    decoder_start_token_id: u32,
    max_positions: usize,
}

impl BartZeroShotClassifier {
    pub fn supports(config: &BartConfig) -> bool {
        ["entailment", "contradiction"]
            .iter()
            .all(|name| config.id2label.values().any(|label| label.eq_ignore_ascii_case(name)))
    }

    pub fn new(config: &BartConfig, weights: &crate::weights::Weights, device: burn::tensor::Device) -> nim_error::Result<Self> {
        let labels = config.labels()?;
        let index = |name: &str| {
            labels
                .iter()
                .position(|label| label.eq_ignore_ascii_case(name))
                .ok_or_else(|| nim_error::Diagnostic::message(format!("NLI model is missing {name}")))
        };

        let entailment = index("entailment")?;
        let contradiction = index("contradiction")?;
        let tokens = token_name(weights, "model.shared")?;

        Ok(Self {
            model: Mutex::new((
                BartEncoder::new(weights, config, device.clone(), tokens)?,
                BartDecoder::new(weights, config, device.clone(), tokens)?,
            )),
            head: BartClassifierHead::new(weights, config, device.clone())?,
            device,
            labels,
            entailment,
            contradiction,
            eos_token_id: config.eos_token_id,
            decoder_start_token_id: config.decoder_start_token_id,
            max_positions: config.max_position_embeddings,
        })
    }

    fn logits(&self, ids: &[u32]) -> nim_error::Result<Vec<f32>> {
        let input = Tensor::<2, Int>::from_data(
            TensorData::new(ids.iter().map(|id| i64::from(*id)).collect(), [1, ids.len()]),
            &self.device,
        );

        Forward::forward(self, input)?
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)
    }

    fn custom_text(&self, model: &Model, text: &[&str], options: ClassifyOptions) -> nim_error::Result<Vec<Vec<Classification>>> {
        let mut tokenizer = model.tokenizer()?.clone();
        tokenizer.with_padding(None);
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: self.max_positions,
                strategy: TruncationStrategy::OnlyFirst,
                ..Default::default()
            }))
            .map_err(nim_error::Diagnostic::message)?;

        let labels = options
            .labels
            .ok_or_else(|| nim_error::Diagnostic::message("custom labels are required"))?;

        text.iter()
            .map(|text| {
                let logits = labels
                    .iter()
                    .map(|label| {
                        let hypothesis = options.hypothesis_template.replace("{}", label);
                        let encoding = tokenizer
                            .encode((*text, hypothesis.as_str()), true)
                            .map_err(nim_error::Diagnostic::message)?;
                        self.logits(encoding.get_ids())
                    })
                    .collect::<nim_error::Result<Vec<_>>>()?;
                let scores = if options.multi_label || labels.len() == 1 {
                    logits
                        .iter()
                        .map(|row| softmax(&[row[self.contradiction] as f64, row[self.entailment] as f64])[1])
                        .collect()
                } else {
                    softmax(&logits.iter().map(|row| row[self.entailment] as f64).collect::<Vec<_>>())
                };

                Ok(labels
                    .iter()
                    .zip(scores)
                    .map(|(label, score)| Classification {
                        name: String::from("classification"),
                        label: label.clone(),
                        score,
                        spans: vec![Span::Offset(Offset::new(0, text.chars().count() as u32))],
                    })
                    .collect())
            })
            .collect()
    }

    fn text(&self, model: &Model, text: &[&str]) -> nim_error::Result<Vec<Vec<Classification>>> {
        let mut tokenizer = model.tokenizer()?.clone();
        tokenizer.with_padding(None);
        tokenizer
            .with_truncation(Some(TruncationParams {
                max_length: self.max_positions,
                ..Default::default()
            }))
            .map_err(nim_error::Diagnostic::message)?;

        text.iter()
            .map(|text| {
                let encoding = tokenizer.encode(*text, true).map_err(nim_error::Diagnostic::message)?;
                let logits = self.logits(encoding.get_ids())?;
                let scores = softmax(&logits.into_iter().map(f64::from).collect::<Vec<_>>());
                let (index, score) = scores
                    .into_iter()
                    .enumerate()
                    .max_by(|left, right| left.1.total_cmp(&right.1))
                    .ok_or_else(|| nim_error::Diagnostic::message("empty NLI classification output"))?;

                Ok(vec![Classification {
                    name: String::from("classification"),
                    label: self.labels[index].clone(),
                    score,
                    spans: vec![Span::Offset(Offset::new(0, text.chars().count() as u32))],
                }])
            })
            .collect()
    }
}

impl Forward for BartZeroShotClassifier {
    type Input = Tensor<2, Int>;
    type Output = Tensor<2>;

    fn forward(&self, input: Self::Input) -> nim_error::Result<Self::Output> {
        let [batch, seq] = input.dims();

        if batch == 0 || seq == 0 {
            return Err(nim_error::Diagnostic::message("empty classification input"));
        }

        let ids = input
            .clone()
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec_as::<i64>()
            .map_err(nim_error::Diagnostic::message)?;
        let eos = ids
            .chunks_exact(seq)
            .map(|row| {
                row.iter()
                    .rposition(|id| *id == i64::from(self.eos_token_id))
                    .ok_or_else(|| nim_error::Diagnostic::message("NLI input is missing EOS"))
            })
            .collect::<nim_error::Result<Vec<_>>>()?;
        let start = Tensor::<2, Int>::full([batch, 1], i64::from(self.decoder_start_token_id), &self.device);
        let shifted = Tensor::cat(vec![start, input.clone().slice([0..batch, 0..seq - 1])], 1);
        let mask = (0..seq)
            .flat_map(|i| (0..seq).map(move |j| if j > i { f32::NEG_INFINITY } else { 0.0 }))
            .collect();
        let mask = Tensor::from_data(TensorData::new(mask, [seq, seq]), &self.device);
        let mut model = self
            .model
            .lock()
            .map_err(|_| nim_error::Diagnostic::message("NLI model lock poisoned"))?;
        let (encoder, decoder) = &mut *model;
        decoder.reset_kv_cache();
        let encoded = encoder.forward(input)?;
        let output = decoder.forward(shifted, Some(encoded), 0, mask);
        decoder.reset_kv_cache();
        let output = output?;
        let hidden = output.dims()[2];
        let pooled = eos
            .into_iter()
            .enumerate()
            .map(|(index, position)| output.clone().slice([index..index + 1, position..position + 1, 0..hidden]))
            .collect();
        let logits = self.head.forward(Tensor::cat(pooled, 0))?;
        let labels = logits.dims()[2];
        Ok(logits.reshape([batch, labels]))
    }
}

impl Classify for BartZeroShotClassifier {
    fn classify<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: ClassifyOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<Classification>>>> + Send + 'a>> {
        Box::pin(async move {
            if options.media_type != MediaType::Text {
                return Err(model.error(format!("unsupported media type: expected Text, got {:?}", options.media_type)));
            }

            let text = input
                .iter()
                .map(|bytes| std::str::from_utf8(bytes).map_err(nim_error::Diagnostic::from))
                .collect::<Result<Vec<_>, _>>()?;
            options.validate()?;

            let out = match (options.mode, &options.labels) {
                (ClassifyMode::Whole, Some(_)) => Ok(self
                    .custom_text(model, &text, options.clone())?
                    .into_iter()
                    .map(|classifications| zero_shot::select(classifications, options.multi_label))
                    .collect()),
                (ClassifyMode::Whole, None) => self.text(model, &text),
                (ClassifyMode::Regions, Some(_)) => zero_shot::entities(self, model, input, options.clone())
                    .await?
                    .into_iter()
                    .map(|classifications| zero_shot::retain(classifications, options.clone(), options.min_score))
                    .collect(),
                (ClassifyMode::Regions, None) => Err(nim_error::Diagnostic::message(
                    "NLI span classification requires custom labels",
                )),
            }?;

            out.into_iter()
                .map(|classifications| options.apply(classifications))
                .collect()
        })
    }
}
