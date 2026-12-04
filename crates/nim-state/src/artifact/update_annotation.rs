use crate::{AnnotationContent, AnnotationId, ArtifactAnnotation, ArtifactId, ArtifactService, Span};

#[derive(Debug, Default)]
pub struct ArtifactAnnotationUpdate {
    pub content: Option<AnnotationContent>,
    pub spans: Option<Vec<Span>>,
    pub confidence: Option<f32>,
    pub embedding: Option<Vec<f32>>,
}

impl<'a> ArtifactService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn update_annotation(
        &self,
        artifact_id: ArtifactId,
        id: AnnotationId,
        value: ArtifactAnnotationUpdate,
    ) -> nim_error::Result<ArtifactAnnotation> {
        let mut row = self
            .storage
            .artifact_annotations()
            .find_by_id(artifact_id.into(), id.into())
            .await?;

        if let Some(value) = value.content {
            row.content = serde_json::to_value(value)?;
        }

        if let Some(value) = value.spans {
            row.spans = serde_json::to_value(value)?;
        }

        if let Some(value) = value.confidence {
            row.confidence = value;
        }

        if let Some(value) = value.embedding {
            row.embedding = Some(value.into());
        }

        self.storage.artifact_annotations().update(row).await?.try_into()
    }
}
