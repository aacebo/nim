#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    General,
    Currency,
    Define,
    Dictionaries,
    Images,
    Packages,
    Files,
    IT,
    News,
    Map,
    Music,
    Radio,
    Repos,
    Lyrics,
    Translate,

    #[serde(rename = "q&a")]
    QuestionAnswer,

    #[serde(rename = "software wikis")]
    SoftwareWikis,

    #[serde(rename = "stock images")]
    StockImages,

    #[serde(rename = "social media")]
    SocialMedia,

    #[serde(rename = "scientific publications")]
    ScientificPublications,
    Science,

    Videos,
    Web,
    Wikimedia,
    Weather,

    #[serde(other)]
    Other,
}
