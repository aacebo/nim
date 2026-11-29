use std::sync::Arc;

use nim_ai::models::ModelId;
use nim_ai::resources::{DataSource, Repository};

use crate::hf::HuggingFaceRepository;

pub struct HuggingFace;

impl DataSource for HuggingFace {
    fn load<'a>(&'a self, id: &'a ModelId) -> futures_util::future::BoxFuture<'a, nim_error::Result<Arc<dyn Repository>>> {
        Box::pin(async move { Ok(Arc::new(HuggingFaceRepository::new(id)?) as Arc<dyn Repository>) })
    }
}
