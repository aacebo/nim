use crate::{AnnotationContent, ArtifactAnnotation, ArtifactId, ArtifactService};

impl<'a> ArtifactService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn find_annotation_by_content(
        &self,
        artifact_id: ArtifactId,
        content: &AnnotationContent,
    ) -> nim_error::Result<Option<ArtifactAnnotation>> {
        self.storage
            .artifact_annotations()
            .find_by_artifact_content(artifact_id.into(), serde_json::to_value(content)?)
            .await?
            .map(TryInto::try_into)
            .transpose()
    }
}
