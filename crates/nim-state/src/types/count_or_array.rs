#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum CountOrArray<T> {
    Count(usize),
    Array(Vec<T>),
}

impl<T> Default for CountOrArray<T> {
    fn default() -> Self {
        Self::Count(0)
    }
}
