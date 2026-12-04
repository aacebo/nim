use crate::{AnnotationContent, MessageAnnotation, MessageId, MessageService};

impl<'a> MessageService<'a> {
    #[tracing::instrument(skip(self))]
    pub async fn find_annotation_by_content(
        &self,
        message_id: MessageId,
        content: &AnnotationContent,
    ) -> nim_error::Result<Option<MessageAnnotation>> {
        self.storage
            .message_annotations()
            .find_by_message_content(message_id.into(), serde_json::to_value(content)?)
            .await?
            .map(TryInto::try_into)
            .transpose()
    }
}
