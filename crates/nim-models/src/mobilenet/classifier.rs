use burn::tensor::{Tensor, activation};

use nim_ai::{Classification, Classify, ClassifyMode, ClassifyOptions, Forward, MediaType, Model, Span};

use super::config::MobileNetConfig;
use super::model::MobileNetModel;
use super::processor::MobileNetProcessor;

pub struct MobileNetClassifier {
    model: MobileNetModel,
    processor: MobileNetProcessor,
    labels: Vec<String>,
}

impl MobileNetClassifier {
    pub fn new(
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
        config: MobileNetConfig,
        processor: MobileNetProcessor,
    ) -> nim_error::Result<Self> {
        let labels: Vec<String> = config.id2label.clone().into_values().collect();
        Ok(Self {
            model: MobileNetModel::new(weights, &config, device, labels.len())?,
            processor,
            labels,
        })
    }
}

impl Forward for MobileNetClassifier {
    type Input = Tensor<4>;
    type Output = Tensor<2>;

    fn forward(&self, input: Self::Input) -> nim_error::Result<Self::Output> {
        self.model.forward(input)
    }
}

impl Classify for MobileNetClassifier {
    fn classify<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: ClassifyOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<Classification>>>> + Send + 'a>> {
        Box::pin(async move {
            if options.media_type != MediaType::Image {
                return Err(model.error(format!(
                    "unsupported media type: expected Image, got {:?}",
                    options.media_type
                )));
            }

            options.validate()?;

            if options.mode != ClassifyMode::Whole
                || options.labels.is_some()
                || options.multi_label
                || options.hypothesis_template != ClassifyOptions::new(options.media_type).hypothesis_template
            {
                return Err(nim_error::Diagnostic::message(
                    "this classifier only supports whole-input classification with fixed labels",
                ));
            }

            input
                .iter()
                .map(|input| {
                    if options.limit == Some(0) {
                        return Ok(Vec::new());
                    }

                    let (input, bounds) = self.processor.tensor(input, model.device())?;
                    let probabilities = activation::softmax(Forward::forward(self, input)?, 1)
                        .try_into_data()
                        .map_err(nim_error::Diagnostic::message)?
                        .try_to_vec::<f32>()
                        .map_err(nim_error::Diagnostic::message)?;
                    let mut labels: Vec<Classification> = probabilities
                        .iter()
                        .enumerate()
                        .map(|(index, score)| Classification {
                            name: String::from("classification"),
                            spans: vec![Span::Space(bounds)],
                            label: self.labels[index].clone(),
                            score: *score as f64,
                        })
                        .collect();
                    labels.sort_by(|left, right| right.score.total_cmp(&left.score));
                    options.apply(labels)
                })
                .collect()
        })
    }
}
