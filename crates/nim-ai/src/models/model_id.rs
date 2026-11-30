use std::str::FromStr;

use crate::resources::Uri;

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ModelId {
    Id { group: Option<String>, name: String },
    Uri { uri: Uri },
}

impl ModelId {
    pub fn name(&self) -> String {
        match self {
            Self::Id { .. } => self.to_string(),
            Self::Uri { uri } => uri.name().unwrap_or("??").to_string(),
        }
    }
}

impl FromStr for ModelId {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> nim_error::Result<Self> {
        let scheme = value.starts_with("file://") || value.starts_with("http://") || value.starts_with("https://");

        if scheme || std::path::Path::new(value).is_dir() {
            return Ok(Self::Uri { uri: value.parse()? });
        }

        let Some((group, name)) = value.split_once('/') else {
            if value.is_empty() {
                return Err(nim_error::Diagnostic::message(format!("invalid model id: {value:?}")));
            }

            return Ok(Self::Id {
                group: None,
                name: value.into(),
            });
        };

        if group.is_empty() || name.is_empty() {
            return Err(nim_error::Diagnostic::message(format!("invalid model id: {value:?}")));
        }

        Ok(Self::Id {
            group: Some(group.into()),
            name: name.into(),
        })
    }
}

impl std::fmt::Display for ModelId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Id {
                group: Some(group),
                name,
            } => write!(f, "{group}/{name}"),
            Self::Id { group: None, name } => write!(f, "{name}"),
            Self::Uri { uri } => write!(f, "{uri}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_grouped() {
        let id: ModelId = "facebook/bart-large-cnn".parse().unwrap();
        assert_eq!(
            id,
            ModelId::Id {
                group: Some("facebook".into()),
                name: "bart-large-cnn".into()
            }
        );
        assert_eq!(id.to_string(), "facebook/bart-large-cnn");
    }

    #[test]
    fn parses_ungrouped() {
        let id: ModelId = "gpt-5".parse().unwrap();
        assert_eq!(
            id,
            ModelId::Id {
                group: None,
                name: "gpt-5".into()
            }
        );
        assert_eq!(id.to_string(), "gpt-5");
    }

    #[test]
    fn splits_on_the_first_slash_only() {
        let id: ModelId = "facebook/bart/large".parse().unwrap();
        assert_eq!(
            id,
            ModelId::Id {
                group: Some("facebook".into()),
                name: "bart/large".into()
            }
        );
    }

    #[test]
    fn rejects_empty_segments() {
        for value in ["", "/name", "group/"] {
            assert!(value.parse::<ModelId>().is_err(), "{value:?} should not parse");
        }
    }

    #[test]
    fn serde_round_trips() {
        let id: ModelId = "facebook/bart-large-cnn".parse().unwrap();
        let json = serde_json::to_string(&id).unwrap();

        assert_eq!(json, r#"{"Id":{"group":"facebook","name":"bart-large-cnn"}}"#);
        assert_eq!(serde_json::from_str::<ModelId>(&json).unwrap(), id);
    }
}
