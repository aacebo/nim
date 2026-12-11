use nim_ai::{Classification, Classify, ClassifyMode, ClassifyOptions, Embed, EmbedOptions, MediaType, Model, Span, tasks};

pub struct KeyBert<E: Embed> {
    embedder: E,
}

impl<E: Embed> KeyBert<E> {
    pub fn new(embedder: E) -> Self {
        Self { embedder }
    }
}

impl<E: Embed> Embed for KeyBert<E> {
    fn embed<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move { self.embedder.embed(model, input).await })
    }

    fn embed_with<'a>(
        &'a self,
        model: &'a Model,
        input: &'a [&'a [u8]],
        options: &'a EmbedOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Vec<f32>>>> + Send + 'a>> {
        Box::pin(async move { self.embedder.embed_with(model, input, options).await })
    }
}

impl<E: Embed> Classify for KeyBert<E> {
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

            if options.mode != ClassifyMode::Regions
                || options.labels.is_some()
                || options.multi_label
                || options.hypothesis_template != ClassifyOptions::new(options.media_type).hypothesis_template
            {
                return Err(nim_error::Diagnostic::message(
                    "KeyBERT only supports keyword regions without custom labels",
                ));
            }

            if options.limit == Some(0) {
                return Ok(vec![Vec::new(); input.len()]);
            }

            let out = tasks::keywords_with(self, model, input, usize::MAX).await?;
            out.into_iter()
                .zip(text)
                .map(|(keywords, text)| {
                    let mut classifications: Vec<(String, Classification)> = Vec::new();

                    for keyword in keywords
                        .into_iter()
                        .filter(|keyword| keyword.score as f64 >= options.min_score)
                    {
                        for offset in keyword.offsets {
                            let span = Span::Offset(offset);
                            let source = span.text(text.as_bytes())?;

                            if let Some((_, classification)) = classifications.iter_mut().find(|(source_text, classification)| {
                                source_text == source && classification.label == keyword.text
                            }) {
                                classification.spans.push(span);
                            } else {
                                classifications.push((
                                    source.to_string(),
                                    Classification {
                                        name: String::from("keyword"),
                                        label: keyword.text.clone(),
                                        score: keyword.score as f64,
                                        spans: vec![span],
                                    },
                                ));
                            }
                        }
                    }

                    options.apply(
                        classifications
                            .into_iter()
                            .map(|(_, classification)| classification)
                            .collect(),
                    )
                })
                .collect()
        })
    }
}
