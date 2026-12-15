use crate::{Context, LabelGroup, TextClassifyOptions, Tool};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[schemars(title = "Web Search Query", description = "search the web for some query", extend("additionalProperties" = false))]
pub struct WebSearchToolParams {
    #[serde(alias = "text")]
    #[schemars(description = "The search query.", length(min = 1))]
    pub q: String,
}

pub struct WebSearchTool;

impl Tool for WebSearchTool {
    type Error = nim_error::Diagnostic;
    type Args = WebSearchToolParams;

    fn name(&self) -> &str {
        "web_search"
    }

    fn description(&self) -> String {
        "Search the web for information using the `q` query.".into()
    }

    fn parameters(&self) -> serde_json::Value {
        schemars::generate::SchemaSettings::default()
            .with(|settings| {
                settings.inline_subschemas = true;
                settings.meta_schema = None;
            })
            .into_generator()
            .into_root_schema_for::<Self::Args>()
            .to_value()
    }

    async fn call(&self, ctx: &Context, args: Self::Args) -> Result<nim_chat::ChatMessageContent, Self::Error> {
        use nim_search::Search;

        let classifications = ctx
            .pipelines()
            .text()
            .classify(
                &[&args.q],
                TextClassifyOptions {
                    model: nim_ai::id("valhalla/distilbart-mnli-12-3")?,
                    mode: nim_ai::ClassifyMode::Whole,
                    groups: vec![LabelGroup {
                        labels: Some(vec![
                            nim_search::Category::IT.as_classify_label().to_string(),
                            nim_search::Category::News.as_classify_label().to_string(),
                            nim_search::Category::Map.as_classify_label().to_string(),
                            nim_search::Category::Music.as_classify_label().to_string(),
                            nim_search::Category::Files.as_classify_label().to_string(),
                            nim_search::Category::Images.as_classify_label().to_string(),
                            nim_search::Category::Videos.as_classify_label().to_string(),
                            nim_search::Category::Science.as_classify_label().to_string(),
                            nim_search::Category::SocialMedia.as_classify_label().to_string(),
                        ]),
                        min_score: 0.7,
                        multi_label: true,
                        limit: Some(3),
                        hypothesis: Some(nim_search::Category::hypothesis().to_string()),
                    }],
                },
            )
            .await?
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();

        let mut categories = vec![nim_search::Category::General];

        categories.extend(
            classifications
                .into_iter()
                .filter_map(|c| nim_search::Category::try_from_classify_label(c.label).ok()),
        );

        let res = ctx
            .search(nim_search::Query {
                q: args.q,
                categories,
                safesearch: nim_search::SafeSearch::Off,
                ..Default::default()
            })
            .await?;

        Ok(nim_chat::ChatMessageContent::Parts(vec![
            nim_chat::ChatMessageContentPart::Json {
                json: serde_json::to_value(
                    res.results
                        .iter()
                        .take(5)
                        .map(|v| {
                            serde_json::json!({
                                "title": &v.title,
                                "url": &v.url,
                                "content": &&v.content,
                            })
                        })
                        .collect::<Vec<_>>(),
                )?,
            },
        ]))
    }
}
