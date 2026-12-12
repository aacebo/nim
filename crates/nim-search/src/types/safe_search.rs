#[derive(Debug, Default, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema)]
#[serde(try_from = "u8", into = "u8")]
#[schemars(extend("enum" = [0, 1, 2]))]
pub enum SafeSearch {
    #[default]
    Off,
    Moderate,
    Strict,
}

impl From<SafeSearch> for u8 {
    fn from(value: SafeSearch) -> Self {
        match value {
            SafeSearch::Off => 0,
            SafeSearch::Moderate => 1,
            SafeSearch::Strict => 2,
        }
    }
}

impl TryFrom<u8> for SafeSearch {
    type Error = &'static str;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Off),
            1 => Ok(Self::Moderate),
            2 => Ok(Self::Strict),
            _ => Err("invalid safe search level"),
        }
    }
}
