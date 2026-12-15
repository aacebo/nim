use nim_ai::{Classification, Classify, ClassifyMode, ClassifyOptions, MediaType, Model, Span, TimeRange};

use super::config::Cnn8RnnConfig;
use super::model::Cnn8RnnModel;

pub struct Cnn8RnnClassifier {
    model: Cnn8RnnModel,
    config: Cnn8RnnConfig,
    labels: Vec<String>,
}

impl Cnn8RnnClassifier {
    pub fn new(
        config: Cnn8RnnConfig,
        labels: Vec<String>,
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
    ) -> nim_error::Result<Self> {
        Ok(Self {
            model: Cnn8RnnModel::new(weights, &config, device)?,
            config,
            labels,
        })
    }
}

impl Classify for Cnn8RnnClassifier {
    fn classify<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: ClassifyOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<Classification>>>> + Send + 'a>> {
        Box::pin(async move {
            if options.media_type != MediaType::Audio {
                return Err(model.error(format!(
                    "unsupported media type: expected Audio, got {:?}",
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

                    let (probabilities, duration) = self.model.forward(input, &self.config)?;
                    let mut labels: Vec<_> = probabilities
                        .iter()
                        .enumerate()
                        .map(|(index, score)| Classification {
                            name: String::from("classification"),
                            spans: vec![Span::Time(TimeRange {
                                begin: 0.0,
                                end: duration,
                            })],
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
