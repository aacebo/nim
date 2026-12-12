#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Label {
    Effort(EffortLabel),
    Dimension(DimensionLabel),
    Emotion(EmotionLabel),
    Entity(EntityLabel),
    Sentiment(SentimentLabel),
}

impl Label {
    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        EffortLabel::try_from_classify_label(label.as_ref())
            .map(Into::into)
            .or_else(|_| DimensionLabel::try_from_classify_label(label.as_ref()).map(Into::into))
            .or_else(|_| EmotionLabel::try_from_classify_label(label.as_ref()).map(Into::into))
            .or_else(|_| EntityLabel::try_from_classify_label(label.as_ref()).map(Into::into))
            .or_else(|_| SentimentLabel::try_from_classify_label(label.as_ref()).map(Into::into))
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Effort(v) => v.as_classify_label(),
            Self::Dimension(v) => v.as_classify_label(),
            Self::Emotion(v) => v.as_classify_label(),
            Self::Entity(v) => v.as_classify_label(),
            Self::Sentiment(v) => v.as_classify_label(),
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Effort(label) => label.intensity(),
            Self::Dimension(label) => label.intensity(),
            Self::Emotion(label) => label.intensity(),
            Self::Entity(label) => label.intensity(),
            Self::Sentiment(label) => label.intensity(),
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Effort(label) => 0.4 * label.label_multiplier(),
            Self::Dimension(label) => 0.2 * label.label_multiplier(),
            Self::Emotion(label) => 0.8 * label.label_multiplier(),
            Self::Entity(label) => 0.3 * label.label_multiplier(),
            Self::Sentiment(label) => 0.5 * label.label_multiplier(),
        }
    }
}

impl From<EffortLabel> for Label {
    fn from(value: EffortLabel) -> Self {
        Self::Effort(value)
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

impl From<SentimentLabel> for Label {
    fn from(value: SentimentLabel) -> Self {
        Self::Sentiment(value)
    }
}

impl std::str::FromStr for Label {
    type Err = nim_error::Diagnostic;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let label = serde_json::Value::String(value.into());

        serde_json::from_value::<EffortLabel>(label.clone())
            .map(Into::into)
            .or_else(|_| serde_json::from_value::<DimensionLabel>(label.clone()).map(Into::into))
            .or_else(|_| serde_json::from_value::<EmotionLabel>(label.clone()).map(Into::into))
            .or_else(|_| serde_json::from_value::<EntityLabel>(label.clone()).map(Into::into))
            .or_else(|_| serde_json::from_value::<SentimentLabel>(label).map(Into::into))
            .map_err(|_| nim_error::Diagnostic::message(format!("provided label `{value}` is invalid")))
    }
}

impl std::fmt::Display for Label {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Effort(v) => write!(f, "{v}"),
            Self::Dimension(v) => write!(f, "{v}"),
            Self::Emotion(v) => write!(f, "{v}"),
            Self::Entity(v) => write!(f, "{v}"),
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
    pub fn hypothesis() -> &'static str {
        "The emotion expressed in this text is {}."
    }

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
pub enum EffortLabel {
    #[serde(rename = "small")]
    Small,

    #[serde(rename = "medium")]
    Medium,

    #[serde(rename = "large")]
    Large,

    #[serde(rename = "xlarge")]
    XLarge,
}

impl EffortLabel {
    pub fn hypothesis() -> &'static str {
        "The user's request requires {}."
    }

    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "a simple response with little reasoning" => Ok(Self::Small),
            "a response with some reasoning and a few steps" => Ok(Self::Medium),
            "a complex response with extensive reasoning and many steps" => Ok(Self::Large),
            "an exceptionally complex response with extensive investigation and multiple constraints" => Ok(Self::XLarge),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Small => "a simple response with little reasoning",
            Self::Medium => "a response with some reasoning and a few steps",
            Self::Large => "a complex response with extensive reasoning and many steps",
            Self::XLarge => "an exceptionally complex response with extensive investigation and multiple constraints",
        }
    }

    pub fn intensity(&self) -> f32 {
        match self {
            Self::Small => 0.25,
            Self::Medium => 0.5,
            Self::Large => 0.75,
            Self::XLarge => 1.0,
        }
    }

    pub fn label_multiplier(&self) -> f32 {
        match self {
            Self::Small => 0.25,
            Self::Medium => 0.5,
            Self::Large => 0.75,
            Self::XLarge => 1.0,
        }
    }
}

impl std::fmt::Display for EffortLabel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Small => write!(f, "small"),
            Self::Medium => write!(f, "medium"),
            Self::Large => write!(f, "large"),
            Self::XLarge => write!(f, "xlarge"),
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
    pub fn hypothesis() -> &'static str {
        "The sentiment expressed in this text is {}."
    }

    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "negative or unfavorable" => Ok(Self::Negative),
            "neutral, neither positive nor negative" => Ok(Self::Neutral),
            "positive or favorable" => Ok(Self::Positive),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Negative => "negative or unfavorable",
            Self::Neutral => "neutral, neither positive nor negative",
            Self::Positive => "positive or favorable",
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
pub enum DimensionLabel {
    Spatial,
    Temporal,
}

impl DimensionLabel {
    pub fn hypothesis() -> &'static str {
        "This text refers to {}."
    }

    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "a location or spatial relationship" => Ok(Self::Spatial),
            "a time or temporal relationship" => Ok(Self::Temporal),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Spatial => "a location or spatial relationship",
            Self::Temporal => "a time or temporal relationship",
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
    pub fn hypothesis() -> &'static str {
        "This term refers to {}."
    }

    pub fn try_from_classify_label(label: impl AsRef<str>) -> nim_error::Result<Self> {
        match label.as_ref() {
            "a person" => Ok(Self::Person),
            "an organization" => Ok(Self::Organization),
            "an animal" => Ok(Self::Animal),
            "a place" => Ok(Self::Place),
            "a physical object" => Ok(Self::Object),
            v => Err(nim_error::Diagnostic::message(format!("provided label `{v}` is invalid"))),
        }
    }

    pub fn as_classify_label(&self) -> &'static str {
        match self {
            Self::Person => "a person",
            Self::Organization => "an organization",
            Self::Animal => "an animal",
            Self::Place => "a place",
            Self::Object => "a physical object",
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
