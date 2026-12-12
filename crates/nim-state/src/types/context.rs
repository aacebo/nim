use crate::GeoLocation;

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum ContextAttribute {
    /// `User-Agent`
    Platform { platform: String },

    /// `User-Agent`
    Browser { browser: Browser, version: Option<String> },

    /// `x-language`
    Language { language: String },

    /// `x-location`
    Location { location: GeoLocation },

    ///`x-timezone`
    Timezone { timezone: String },
}

impl ContextAttribute {
    pub fn platform(platform: impl std::fmt::Display) -> Self {
        Self::Platform {
            platform: platform.to_string(),
        }
    }

    pub fn browser(browser: Browser, version: Option<impl std::fmt::Display>) -> Self {
        Self::Browser {
            browser,
            version: version.map(|v| v.to_string()),
        }
    }

    pub fn language(language: impl std::fmt::Display) -> Self {
        Self::Language {
            language: language.to_string(),
        }
    }

    pub fn location(location: GeoLocation) -> Self {
        Self::Location { location }
    }

    pub fn timezone(timezone: impl std::fmt::Display) -> Self {
        Self::Timezone {
            timezone: timezone.to_string(),
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Browser {
    Edge,
    Chrome,
    Safari,

    #[serde(untagged)]
    Other(String),
}

impl Browser {
    pub fn from_user_agent(ua: &str) -> Self {
        if ua.contains("Edg/") || ua.contains("EdgA/") || ua.contains("EdgiOS/") || ua.contains("Edge/") {
            Self::Edge
        } else if ua.contains("Firefox/") || ua.contains("FxiOS/") {
            Self::Other("firefox".into())
        } else if ua.contains("OPR/") || ua.contains("OPT/") {
            Self::Other("opera".into())
        } else if ua.contains("SamsungBrowser/") {
            Self::Other("samsung".into())
        } else if ua.contains("Chrome/") || ua.contains("CriOS/") {
            Self::Chrome
        } else if ua.contains("Safari/") && ua.contains("Version/") {
            Self::Safari
        } else {
            Self::Other(ua.to_owned())
        }
    }
}
