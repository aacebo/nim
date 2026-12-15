use std::collections::BTreeMap;

use burn::tensor::{Device, activation};

use nim_ai::{BoundingBox, Classification, Classify, ClassifyMode, ClassifyOptions, MediaType, Model, Span};

use super::model::DetrModel;
use super::{DetrConfig, DetrProcessor};

pub struct DetrDetector {
    model: DetrModel,
    processor: DetrProcessor,
    labels: BTreeMap<usize, String>,
}

impl DetrDetector {
    pub fn new(
        weights: &crate::weights::Weights,
        device: burn::tensor::Device,
        config: DetrConfig,
        processor: DetrProcessor,
    ) -> nim_error::Result<Self> {
        Ok(Self {
            model: DetrModel::new(weights, &config, device)?,
            processor,
            labels: config.id2label,
        })
    }

    fn regions(&self, input: &[u8], min_score: f64, device: &Device) -> nim_error::Result<Vec<Classification>> {
        let (input, width, height) = self.processor.tensor(input, device)?;
        let (logits, boxes) = self.model.forward(input)?;
        let classes = logits.dims()[2];
        let probabilities = activation::softmax(logits, 2)
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)?;
        let boxes = boxes
            .try_into_data()
            .map_err(nim_error::Diagnostic::message)?
            .try_to_vec::<f32>()
            .map_err(nim_error::Diagnostic::message)?;
        let mut classifications = Vec::new();

        for (scores, bbox) in probabilities.chunks_exact(classes).zip(boxes.as_chunks::<4>().0.iter()) {
            let Some((class_id, &score)) = scores[..scores.len() - 1]
                .iter()
                .enumerate()
                .max_by(|(left_id, left), (right_id, right)| left.total_cmp(right).then_with(|| right_id.cmp(left_id)))
            else {
                continue;
            };

            if (score as f64) < min_score {
                continue;
            }

            let Some(label) = self.labels.get(&class_id) else {
                continue;
            };

            let [center_x, center_y, w, h] = *bbox;

            classifications.push(Classification {
                name: String::from("detection"),
                label: label.clone(),
                score: score as f64,
                spans: vec![Span::Space(BoundingBox {
                    xmin: ((center_x - w / 2.0) * width as f32).clamp(0.0, width as f32),
                    ymin: ((center_y - h / 2.0) * height as f32).clamp(0.0, height as f32),
                    xmax: ((center_x + w / 2.0) * width as f32).clamp(0.0, width as f32),
                    ymax: ((center_y + h / 2.0) * height as f32).clamp(0.0, height as f32),
                })],
            });
        }

        classifications.sort_by(|left, right| right.score.total_cmp(&left.score));
        Ok(classifications)
    }
}

impl Classify for DetrDetector {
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

            if options.labels.is_some()
                || options.multi_label
                || options.hypothesis_template != ClassifyOptions::new(options.media_type).hypothesis_template
            {
                return Err(nim_error::Diagnostic::message("DETR only supports fixed labels"));
            }

            input
                .iter()
                .map(|input| {
                    if options.limit == Some(0) {
                        return Ok(Vec::new());
                    }

                    let classifications = self.regions(
                        input,
                        if options.mode == ClassifyMode::Whole {
                            0.5
                        } else {
                            options.min_score
                        },
                        model.device(),
                    )?;
                    let classifications = if options.mode == ClassifyMode::Whole {
                        let mut labels = BTreeMap::<String, f64>::new();

                        for classification in classifications {
                            labels
                                .entry(classification.label)
                                .and_modify(|score| *score = score.max(classification.score))
                                .or_insert(classification.score);
                        }

                        let mut classifications: Vec<_> = labels
                            .into_iter()
                            .map(|(label, score)| Classification {
                                name: String::from("classification"),
                                label,
                                score,
                                spans: Vec::new(),
                            })
                            .collect();
                        classifications.sort_by(|left, right| right.score.total_cmp(&left.score));
                        classifications
                    } else {
                        classifications
                    };

                    options.apply(classifications)
                })
                .collect()
        })
    }
}
