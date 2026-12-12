/// https://developer.mozilla.org/en-US/docs/Web/API/GeolocationPosition
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct GeoLocation {
    pub coords: GeoCoordinates,
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

/// https://developer.mozilla.org/en-US/docs/Web/API/GeolocationCoordinates#instance_properties
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct GeoCoordinates {
    pub latitude: f64,
    pub longitude: f64,
    pub accuracy: f64,
    pub altitude: Option<f64>,
    pub altitude_accuracy: Option<f64>,
    pub heading: Option<f64>,
    pub speed: Option<f64>,
    pub floor_level: Option<f64>,
}

impl Eq for GeoCoordinates {}

impl PartialEq for GeoCoordinates {
    fn eq(&self, other: &Self) -> bool {
        self.latitude == other.latitude && self.longitude == other.longitude && self.accuracy == other.accuracy
    }
}
