use std::sync::Arc;

use nim_ai::models::ModelId;
use nim_ai::resources::{DataSource, Repository, Uri};

use crate::http::HttpRepository;

pub struct Http {
    base: Uri,
}

impl Http {
    pub fn new(base: Uri) -> Self {
        Self { base }
    }
}

impl DataSource for Http {
    fn load<'a>(&'a self, id: &'a ModelId) -> futures_util::future::BoxFuture<'a, nim_error::Result<Arc<dyn Repository>>> {
        Box::pin(async move { Ok(Arc::new(HttpRepository::new(self.base.join(&id.to_string())?)) as Arc<dyn Repository>) })
    }
}
