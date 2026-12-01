use nim_ai::ModelId;

use crate::Context;

pub struct ModelContext<'a> {
    model: std::sync::Arc<nim_ai::Model>,
    context: Context<'a>,
}

impl<'a> ModelContext<'a> {
    pub async fn load(id: &ModelId, context: Context<'a>) -> nim_error::Result<Self> {
        let model = context
            .models()
            .get_or_build(id, nim_models::load(id, context.data_source))
            .await?;

        Ok(Self { model, context })
    }

    pub fn model(&self) -> &nim_ai::Model {
        &self.model
    }
}

impl<'a> std::ops::Deref for ModelContext<'a> {
    type Target = Context<'a>;

    fn deref(&self) -> &Self::Target {
        &self.context
    }
}
