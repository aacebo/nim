use nim_ai::ModelId;

use crate::Context;

#[derive(Clone)]
pub struct ModelContext {
    model: std::sync::Arc<nim_ai::Model>,
    context: Context,
}

impl ModelContext {
    pub async fn load(id: &ModelId, context: Context) -> nim_error::Result<Self> {
        let model = context
            .models()
            .get_or_build(id, nim_models::load(id, context.data_source.as_ref()))
            .await?;

        Ok(Self { model, context })
    }

    pub fn model(&self) -> &nim_ai::Model {
        &self.model
    }
}

impl std::ops::Deref for ModelContext {
    type Target = Context;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
