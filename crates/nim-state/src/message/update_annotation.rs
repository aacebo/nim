use crate::{AnnotationContent, AnnotationId, MessageAnnotation, MessageId, MessageService, Span, Version};

#[derive(Debug, Default)]
pub struct MessageAnnotationUpdate {
    pub content: Option<AnnotationContent>,
    pub spans: Option<Vec<Span>>,
    pub confidence: Option<f32>,
    pub embedding: Option<Option<Vec<f32>>>,
    pub version: Option<Version>,
}

impl<'a> MessageService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn update_annotation(
        &self,
        message_id: MessageId,
        id: AnnotationId,
        value: MessageAnnotationUpdate,
    ) -> nim_error::Result<MessageAnnotation> {
        let mut row = self
            .storage
            .message_annotations()
            .find_by_id(message_id.into(), id.into())
            .await?;

        if value.version.is_some_and(|version| version != Version::from(row.version)) {
            return row.try_into();
        }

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
            row.embedding = value.map(Into::into);
        }

        self.storage.message_annotations().update(row).await?.try_into()
    }
}
