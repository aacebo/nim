use candle_core::{IndexOp, Tensor};
use candle_nn::{Linear, Module, VarBuilder, ops};

use nim_ai::tasks::{aggregation, classification, decode_entities};
use nim_ai::types::Classification;
use nim_ai::{Classify, ClassifyMode, ClassifyOptions, Context, MediaType, models::Forward};

use super::config::BertConfig;
use super::model::Bert;

pub struct BertClassifier {
    bert: Bert,
    pooler: Option<Linear>,
    classifier: Linear,
    labels: Vec<String>,
    mode: ClassifyMode,
}

impl BertClassifier {
    pub fn new(vars: VarBuilder, config: &BertConfig, mode: ClassifyMode) -> nim_error::Result<Self> {
        let labels = config.labels()?;
        let pooler = vars
            .contains_tensor("pooler.dense.weight")
            .then(|| candle_nn::linear(config.hidden_size, config.hidden_size, vars.pp("pooler").pp("dense")))
            .transpose()?;
        let classifier = candle_nn::linear(config.hidden_size, labels.len(), vars.pp("classifier"))?;

        Ok(Self {
            bert: Bert::new(vars, config)?,
            pooler,
            classifier,
            labels,
            mode,
        })
    }

    fn text(&self, ctx: &Context, text: &[&str]) -> nim_error::Result<Vec<Vec<Classification>>> {
        if text.is_empty() {
            return Ok(Vec::new());
        }

        let batch = ctx.encode(text)?;
        let logits = Forward::forward(self, (batch.ids, batch.mask))?.i((.., 0))?;
        let probabilities = ops::softmax(&logits, 1)?.to_vec2::<f32>()?;

        probabilities
            .into_iter()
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

    fn spans(&self, ctx: &Context, text: &[&str]) -> nim_error::Result<Vec<Vec<Classification>>> {
        text.iter()
            .map(|text| {
                let encoding = ctx.encode_one(text)?;
                let ids = encoding.get_ids();

                if ids.is_empty() {
                    return Ok(Vec::new());
                }

                let shape = (1, ids.len());
                let input = Tensor::from_slice(ids, shape, ctx.device())?;
                let mask = Tensor::from_slice(encoding.get_attention_mask(), shape, ctx.device())?;
                let logits = Forward::forward(self, (input, mask))?;
                let probabilities = ops::softmax(&logits, 2)?.squeeze(0)?.to_vec2::<f32>()?;
                let words = aggregation::words(&probabilities, &encoding, &self.labels)?;

                Ok(decode_entities(words, text, &self.labels))
            })
            .collect()
    }
}

impl Forward for BertClassifier {
    type Input = (Tensor, Tensor);
    type Output = Tensor;

    fn forward(&self, (ids, mask): Self::Input) -> nim_error::Result<Self::Output> {
        let hidden = self.bert.forward(&ids, &mask)?;
        let hidden = match &self.pooler {
            Some(pooler) => pooler.forward(&hidden)?.tanh()?,
            None => hidden,
        };

        Ok(self.classifier.forward(&hidden)?)
    }
}

impl Classify for BertClassifier {
    fn classify<'a>(
        &'a self,
        ctx: &'a Context<'_>,
        input: &'a [&'a [u8]],
        options: ClassifyOptions<'a>,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<Classification>>>> + Send + 'a>> {
        Box::pin(async move {
            if options.media_type != MediaType::Text {
                return Err(ctx.error(format!("unsupported media type: expected Text, got {:?}", options.media_type)));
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
                    ctx.name()
                )));
            }

            if options.mode != self.mode {
                return Err(nim_error::Diagnostic::message(format!(
                    "{} cannot classify in {:?} mode",
                    ctx.name(),
                    options.mode
                )));
            }

            let out = match options.mode {
                ClassifyMode::Whole => self.text(ctx, &text),
                ClassifyMode::Regions => self.spans(ctx, &text),
            }?;

            out.into_iter()
                .map(|classifications| options.apply(classifications))
                .collect()
        })
    }
}
