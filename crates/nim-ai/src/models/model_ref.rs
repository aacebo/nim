use std::str::FromStr;

use crate::models::ModelId;
use crate::resources::{Resource, Uri};

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum ModelRef {
    Hub(ModelId),
    Path(Resource),
}

impl ModelRef {
    pub fn hub(id: ModelId) -> Self {
        Self::Hub(id)
    }

    pub fn path(uri: Uri) -> Self {
        Self::Path(Resource::new(uri))
    }

    pub fn name(&self) -> String {
        match self {
            Self::Hub(v) => v.to_string(),
            Self::Path(v) => v.name().to_string(),
        }
    }
}

impl std::fmt::Display for ModelRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Hub(id) => write!(f, "{id}"),
            Self::Path(resource) => write!(f, "{resource}"),
        }
    }
}

impl FromStr for ModelRef {
    type Err = nim_error::Diagnostic;

    fn from_str(model: &str) -> std::result::Result<Self, Self::Err> {
        let scheme = model.starts_with("file://") || model.starts_with("http://") || model.starts_with("https://");

        if scheme || std::path::Path::new(model).is_dir() {
            Ok(Self::path(model.parse::<Uri>()?))
        } else {
            Ok(Self::hub(model.parse::<ModelId>()?))
        }
    }
}
