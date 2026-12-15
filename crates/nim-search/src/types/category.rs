#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    /// General web searches, factual information, websites, and broad research.
    General,

    /// Software, programming, technical documentation, repositories, and technology.
    IT,

    /// Recent events, breaking news, journalism, and current affairs.
    News,

    /// Geographic locations, addresses, landmarks, and places of interest.
    Map,

    /// Songs, albums, artists, lyrics, and other musical content.
    Music,

    /// Downloadable files, documents, archives, and digital resources.
    Files,

    /// Images, photographs, illustrations, diagrams, and other visual content.
    Images,

    /// Videos, tutorials, demonstrations, and other audiovisual content.
    Videos,

    /// Scientific research, academic publications, scholarly articles, and studies.
    Science,

    /// Social media posts, community discussions, opinions, and user-generated content.
    #[serde(rename = "social media")]
    SocialMedia,
}

impl Category {
    pub fn hypothesis() -> &'static str {
        "The subject of the message is {}."
    }

    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "General web searches, factual information, websites, and broad research." => Ok(Self::General),
            "Software, programming, technical documentation, repositories, and technology." => Ok(Self::IT),
            "Recent events, breaking news, journalism, and current affairs." => Ok(Self::News),
            "Geographic locations, addresses, landmarks, and places of interest." => Ok(Self::Map),
            "Songs, albums, artists, lyrics, and other musical content." => Ok(Self::Music),
            "Downloadable files, documents, archives, and digital resources." => Ok(Self::Files),
            "Images, photographs, illustrations, diagrams, and other visual content." => Ok(Self::Images),
            "Videos, tutorials, demonstrations, and other audiovisual content." => Ok(Self::Videos),
            "Scientific research, academic publications, scholarly articles, and studies." => Ok(Self::Science),
            "Social media posts, community discussions, opinions, and user-generated content." => Ok(Self::SocialMedia),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::General => "General web searches, factual information, websites, and broad research.",
            Self::IT => "Software, programming, technical documentation, repositories, and technology.",
            Self::News => "Recent events, breaking news, journalism, and current affairs.",
            Self::Map => "Geographic locations, addresses, landmarks, and places of interest.",
            Self::Music => "Songs, albums, artists, lyrics, and other musical content.",
            Self::Files => "Downloadable files, documents, archives, and digital resources.",
            Self::Images => "Images, photographs, illustrations, diagrams, and other visual content.",
            Self::Videos => "Videos, tutorials, demonstrations, and other audiovisual content.",
            Self::Science => "Scientific research, academic publications, scholarly articles, and studies.",
            Self::SocialMedia => "Social media posts, community discussions, opinions, and user-generated content.",
        }
    }
}
