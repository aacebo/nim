#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Label {
    Complexity(ComplexityLabel),
    Dimension(DimensionLabel),
    Emotion(EmotionLabel),
    Entity(EntityLabel),
    Focus(FocusLabel),
    Sentiment(SentimentLabel),
}

impl Label {
    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        ComplexityLabel::try_from_classify_label(label.as_ref())
            .map(Into::into)
            .or_else(|_| DimensionLabel::try_from_classify_label(label.as_ref()).map(Into::into))
            .or_else(|_| EmotionLabel::try_from_classify_label(label.as_ref()).map(Into::into))
            .or_else(|_| EntityLabel::try_from_classify_label(label.as_ref()).map(Into::into))
            .or_else(|_| FocusLabel::try_from_classify_label(label.as_ref()).map(Into::into))
            .or_else(|_| SentimentLabel::try_from_classify_label(label.as_ref()).map(Into::into))
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Complexity(v) => v.as_classify_label(),
            Self::Dimension(v) => v.as_classify_label(),
            Self::Emotion(v) => v.as_classify_label(),
            Self::Entity(v) => v.as_classify_label(),
            Self::Focus(v) => v.as_classify_label(),
            Self::Sentiment(v) => v.as_classify_label(),
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Complexity(label) => label.intensity(),
            Self::Dimension(label) => label.intensity(),
            Self::Emotion(label) => label.intensity(),
            Self::Entity(label) => label.intensity(),
            Self::Focus(label) => label.intensity(),
            Self::Sentiment(label) => label.intensity(),
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Complexity(label) => 0.4 * label.label_multiplier(),
            Self::Dimension(label) => 0.2 * label.label_multiplier(),
            Self::Emotion(label) => 0.8 * label.label_multiplier(),
            Self::Entity(label) => 0.3 * label.label_multiplier(),
            Self::Focus(label) => 0.6 * label.label_multiplier(),
            Self::Sentiment(label) => 0.5 * label.label_multiplier(),
        }
    }
}

impl From<ComplexityLabel> for Label {
    fn from(value: ComplexityLabel) -> Self {
        Self::Complexity(value)
    }
}

impl From<DimensionLabel> for Label {
    fn from(value: DimensionLabel) -> Self {
        Self::Dimension(value)
    }
}

impl From<EmotionLabel> for Label {
    fn from(value: EmotionLabel) -> Self {
        Self::Emotion(value)
    }
}

impl From<EntityLabel> for Label {
    fn from(value: EntityLabel) -> Self {
        Self::Entity(value)
    }
}

impl From<FocusLabel> for Label {
    fn from(value: FocusLabel) -> Self {
        Self::Focus(value)
    }
}

impl From<SentimentLabel> for Label {
    fn from(value: SentimentLabel) -> Self {
        Self::Sentiment(value)
    }
}

impl std::str::FromStr for Label {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let label = serde_json::Value::String(value.into());

        serde_json::from_value::<ComplexityLabel>(label.clone())
            .map(Into::into)
            .or_else(|_| serde_json::from_value::<DimensionLabel>(label.clone()).map(Into::into))
            .or_else(|_| serde_json::from_value::<EmotionLabel>(label.clone()).map(Into::into))
            .or_else(|_| serde_json::from_value::<EntityLabel>(label.clone()).map(Into::into))
            .or_else(|_| serde_json::from_value::<FocusLabel>(label.clone()).map(Into::into))
            .or_else(|_| serde_json::from_value::<SentimentLabel>(label).map(Into::into))
            .map_err(|_| nim_error::Diagnostic::message(format!("provided label `{value}` is invalid")))
    }
}

impl std::fmt::Display for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Complexity(v) => write!(f, "{v}"),
            Self::Dimension(v) => write!(f, "{v}"),
            Self::Emotion(v) => write!(f, "{v}"),
            Self::Entity(v) => write!(f, "{v}"),
            Self::Focus(v) => write!(f, "{v}"),
            Self::Sentiment(v) => write!(f, "{v}"),
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmotionLabel {
    Sad,
    Angry,
    Happy,
}

impl EmotionLabel {
    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "sad" => Ok(Self::Sad),
            "angry" => Ok(Self::Angry),
            "happy" => Ok(Self::Happy),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Sad => "sad",
            Self::Angry => "angry",
            Self::Happy => "happy",
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Sad => 0.7,
            Self::Angry => 1.0,
            Self::Happy => 0.8,
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Sad => 0.8,
            Self::Angry => 1.0,
            Self::Happy => 0.7,
        }
    }
}

impl std::fmt::Display for EmotionLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Sad => write!(f, "sad"),
            Self::Angry => write!(f, "angry"),
            Self::Happy => write!(f, "happy"),
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ComplexityLabel {
    #[serde(rename = "simple")]
    Low,

    #[serde(rename = "non-trivial")]
    Medium,

    #[serde(rename = "complex")]
    High,
}

impl ComplexityLabel {
    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "simple" => Ok(Self::Low),
            "non-trivial" => Ok(Self::Medium),
            "complex" => Ok(Self::High),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Low => "simple",
            Self::Medium => "non-trivial",
            Self::High => "complex",
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Low => 0.3,
            Self::Medium => 0.6,
            Self::High => 1.0,
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Low => 0.3,
            Self::Medium => 0.6,
            Self::High => 1.0,
        }
    }
}

impl std::fmt::Display for ComplexityLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Low => write!(f, "simple"),
            Self::Medium => write!(f, "non-trivial"),
            Self::High => write!(f, "complex"),
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SentimentLabel {
    Negative,
    Neutral,
    Positive,
}

impl SentimentLabel {
    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "negative" => Ok(Self::Negative),
            "neutral" => Ok(Self::Neutral),
            "positive" => Ok(Self::Positive),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Negative => "negative",
            Self::Neutral => "neutral",
            Self::Positive => "positive",
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Negative => 1.0,
            Self::Neutral => 0.0,
            Self::Positive => 0.8,
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Negative => 1.0,
            Self::Neutral => 0.0,
            Self::Positive => 0.8,
        }
    }
}

impl std::fmt::Display for SentimentLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Negative => write!(f, "negative"),
            Self::Neutral => write!(f, "neutral"),
            Self::Positive => write!(f, "positive"),
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusLabel {
    Internal,
    External,
}

impl FocusLabel {
    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "internal" => Ok(Self::Internal),
            "external" => Ok(Self::External),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::External => "external",
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Internal => 1.0,
            Self::External => 0.8,
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Internal => 1.0,
            Self::External => 0.8,
        }
    }
}

impl std::fmt::Display for FocusLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Internal => write!(f, "internal"),
            Self::External => write!(f, "external"),
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimensionLabel {
    Spatial,
    Temporal,
}

impl DimensionLabel {
    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "spatial" => Ok(Self::Spatial),
            "temporal" => Ok(Self::Temporal),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Spatial => "spatial",
            Self::Temporal => "temporal",
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Spatial => 1.0,
            Self::Temporal => 1.0,
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Spatial => 1.0,
            Self::Temporal => 1.0,
        }
    }
}

impl std::fmt::Display for DimensionLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Spatial => write!(f, "spatial"),
            Self::Temporal => write!(f, "temporal"),
        }
    }
}

#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityLabel {
    Person,
    Organization,
    Animal,
    Place,
    Object,
}

impl EntityLabel {
    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "person" => Ok(Self::Person),
            "organization" => Ok(Self::Organization),
            "animal" => Ok(Self::Animal),
            "place" => Ok(Self::Place),
            "object" => Ok(Self::Object),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Person => "person",
            Self::Organization => "organization",
            Self::Animal => "animal",
            Self::Place => "place",
            Self::Object => "object",
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Person => 1.0,
            Self::Animal => 0.8,
            Self::Place => 0.7,
            Self::Organization => 0.6,
            Self::Object => 0.5,
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Person => 1.0,
            Self::Animal => 0.8,
            Self::Place => 0.7,
            Self::Organization => 0.6,
            Self::Object => 0.5,
        }
    }
}

impl std::fmt::Display for EntityLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Person => write!(f, "person"),
            Self::Organization => write!(f, "organization"),
            Self::Animal => write!(f, "animal"),
            Self::Place => write!(f, "place"),
            Self::Object => write!(f, "object"),
        }
    }
}
