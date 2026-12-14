use nim_store::ArtifactRow;

use crate::{Artifact, ArtifactContent, ArtifactService, ContextAttribute, Embedding};

#[derive(Debug)]
pub struct ArtifactCreate {
    pub name: String,
    pub content: ArtifactContent,
    pub context: Vec<ContextAttribute>,
    pub summary: Option<String>,
    pub embedding: Option<Embedding>,
    pub confidence: Option<f32>,
    pub salience: Option<f32>,
    pub strength: Option<f32>,
}

impl<'a> ArtifactService<'a> {
    #[tracing::instrument(skip(self, value))]
    pub async fn create(&self, value: ArtifactCreate) -> nim_error::Result<Artifact> {
        let now = chrono::Utc::now();
        let row = self
            .storage
            .artifacts()
            .create(ArtifactRow {
                id: uuid::Uuid::now_v7(),
                version: 0,
                name: value.name,
                content: serde_json::to_value(value.content)?,
                context: serde_json::to_value(value.context)?,
                summary: value.summary,
                embedding: value.embedding.map(Into::into),
                confidence: value.confidence.unwrap_or_default(),
                salience: value.salience.unwrap_or_default(),
                strength: value.strength.unwrap_or_default(),
                annotations: Default::default(),
                tasks: serde_json::json!(0),
                created_at: now,
                updated_at: now,
            })
            .await?;

        row.try_into()
    }
}
