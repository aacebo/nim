use std::sync::Mutex;

use burn::tensor::{Int, Tensor, TensorData, activation};

use nim_ai::{
    Classification, Classify, ClassifyMode, ClassifyOptions, Forward, MediaType, Model,
    tasks::{aggregation, classification, decode_entities},
};

use super::config::BartConfig;
use super::model::{BartClassifierHead, BartEncoder, token_name};

pub struct BartClassifier {
    encoder: Mutex<BartEncoder>,
    head: BartClassifierHead,
    device: burn::tensor::Device,
    labels: Vec<String>,
    mode: ClassifyMode,
}

impl BartClassifier {
    pub fn new(
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
        config: &BartConfig,
        mode: ClassifyMode,
    ) -> nim_error::Result<Self> {
        let tokens = token_name(weights, "model.encoder.embed_tokens")?;
        Ok(Self {
            encoder: Mutex::new(BartEncoder::new(weights, config, device.clone(), tokens)?),
            head: BartClassifierHead::new(weights, config, device.clone())?,
            device,
            labels: config.labels()?,
            mode,
        })
    }

    fn text(&self, model: &Model, text: &[&str]) -> nim_error::Result<Vec<Vec<Classification>>> {
        text.iter()
            .map(|text| {
                let encoding = model.encode_one(text)?;
                let ids = encoding.get_ids();

                if ids.is_empty() {
                    return Err(nim_error::Diagnostic::message("empty classification input"));
                }

                let input = Tensor::<2, Int>::from_data(
                    TensorData::new(ids.iter().map(|id| i64::from(*id)).collect(), [1, ids.len()]),
                    &self.device,
                );
                let logits = Forward::forward(self, input)?;
                let [_, seq, labels] = logits.dims();
                let last = logits.slice([0..1, seq - 1..seq, 0..labels]);
                let scores = activation::softmax(last, 2)
                    .try_into_data()
                    .map_err(nim_error::Diagnostic::message)?
                    .try_to_vec::<f32>()
                    .map_err(nim_error::Diagnostic::message)?;
                let (index, score) = scores
                    .iter()
                    .enumerate()
                    .max_by(|(_, left), (_, right)| left.total_cmp(right))
                    .ok_or_else(|| nim_error::Diagnostic::message("empty classification output"))?;

                Ok(vec![classification(&self.labels, index, *score as f64, text)])
            })
            .collect()
    }

    fn spans(&self, model: &Model, text: &[&str]) -> nim_error::Result<Vec<Vec<Classification>>> {
        text.iter()
            .map(|text| {
                let encoding = model.encode_one(text)?;
                let ids = encoding.get_ids();

                if ids.is_empty() {
                    return Ok(Vec::new());
                }

                let input = Tensor::<2, Int>::from_data(
                    TensorData::new(ids.iter().map(|id| i64::from(*id)).collect(), [1, ids.len()]),
                    &self.device,
                );
                let logits = Forward::forward(self, input)?;
                let labels = logits.dims()[2];
                let values = activation::softmax(logits, 2)
                    .try_into_data()
                    .map_err(nim_error::Diagnostic::message)?
                    .try_to_vec::<f32>()
                    .map_err(nim_error::Diagnostic::message)?;
                let probabilities = values.chunks_exact(labels).map(|row| row.to_vec()).collect::<Vec<_>>();
                let words = aggregation::words(&probabilities, &encoding, &self.labels)?;

                Ok(decode_entities(words, text, &self.labels))
            })
            .collect()
    }
}

impl Forward for BartClassifier {
    type Input = Tensor<2, Int>;
    type Output = Tensor<3>;

    fn forward(&self, input: Self::Input) -> nim_error::Result<Self::Output> {
        let mut encoder = self
            .encoder
            .lock()
            .map_err(|_| nim_error::Diagnostic::message("entity classification model lock poisoned"))?;

        let output = encoder.forward(input)?;
        self.head.forward(output)
    }
}

impl Classify for BartClassifier {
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

            if options.labels.is_some()
                || options.multi_label
                || options.hypothesis_template != ClassifyOptions::new(options.media_type).hypothesis_template
            {
                return Err(nim_error::Diagnostic::message(format!(
                    "{} only supports fixed labels",
                    model.id()
                )));
            }

            if options.mode != self.mode {
                return Err(nim_error::Diagnostic::message(format!(
                    "{} cannot classify in {:?} mode",
                    model.id(),
                    options.mode
                )));
            }

            let out = match options.mode {
                ClassifyMode::Whole => self.text(model, &text),
                ClassifyMode::Regions => self.spans(model, &text),
            }?;

            out.into_iter()
                .map(|classifications| options.apply(classifications))
                .collect()
        })
    }
}
