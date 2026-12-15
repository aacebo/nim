use burn::tensor::{Int, Tensor, activation};

use nim_ai::{
    Classification, Classify, ClassifyMode, ClassifyOptions, Forward, MediaType, Model,
    tasks::{aggregation, classification, decode_entities},
};

use super::config::BertConfig;
use super::model::{Bert, BertClassifierHead};

pub struct BertClassifier {
    bert: Bert,
    head: BertClassifierHead,
    labels: Vec<String>,
    mode: ClassifyMode,
}

impl BertClassifier {
    pub fn new(
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
        config: &BertConfig,
        mode: ClassifyMode,
    ) -> nim_error::Result<Self> {
        let labels = config.labels()?;
        let head = if config.model_type == nim_ai::ModelType::Roberta && mode == ClassifyMode::Whole {
            BertClassifierHead::roberta(weights, device.clone(), config.hidden_size, labels.len())?
        } else {
            BertClassifierHead::new(weights, device.clone(), config.hidden_size, labels.len())?
        };

        Ok(Self {
            bert: Bert::new(weights, device, config)?,
            head,
            labels,
            mode,
        })
    }

    fn text(&self, model: &Model, text: &[&str]) -> nim_error::Result<Vec<Vec<Classification>>> {
        if text.is_empty() {
            return Ok(Vec::new());
        }

        let encodings = model
            .tokenizer()?
            .encode_batch(text.to_vec(), true)
            .map_err(nim_error::Diagnostic::message)?;
        let logits = self.head.forward(self.bert.forward_encodings(&encodings)?)?;
        let [rows, _, labels] = logits.dims();
        let logits = logits.slice([0..rows, 0..1, 0..labels]).reshape([rows, labels]);
        let probabilities = activation::softmax(logits, 1)
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)?;

        probabilities
            .chunks_exact(labels)
            .zip(text)
            .map(|(scores, text)| {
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

                let logits = self
                    .head
                    .forward(self.bert.forward_encodings(std::slice::from_ref(&encoding))?)?;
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

impl Forward for BertClassifier {
    type Input = (Tensor<2, Int>, Tensor<2, Int>);
    type Output = Tensor<3>;

    fn forward(&self, (ids, mask): Self::Input) -> nim_error::Result<Self::Output> {
        let hidden = self.bert.forward(&ids, &mask)?;
        self.head.forward(hidden)
    }
}

impl Classify for BertClassifier {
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
