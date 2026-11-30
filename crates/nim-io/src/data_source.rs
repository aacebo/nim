use std::sync::Arc;

use nim_ai::models::ModelId;
use nim_ai::resources::{DataSource, Repository, Uri};

#[derive(Default)]
pub struct DefaultDataSource;

impl DataSource for DefaultDataSource {
    fn load<'a>(
        &'a self,
        id: &'a ModelId,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Arc<dyn Repository>>> + Send + 'a>> {
        Box::pin(async move {
            match id {
                ModelId::Id { .. } => {
                    #[cfg(feature = "hf")]
                    {
                        Ok(Arc::new(crate::hf::HuggingFaceRepository::new(id)?) as Arc<dyn Repository>)
                    }
                    #[cfg(not(feature = "hf"))]
                    {
                        let root = nim_ai::resources::cache::dir()
                            .ok_or_else(|| nim_error::Diagnostic::message("model cache directory is unavailable"))?;
                        Ok(Arc::new(crate::fs::FileSystemRepository::new(root.join(id.to_string()))) as Arc<dyn Repository>)
                    }
                }
                ModelId::Uri { uri } => match uri {
                    Uri::Local(path) => Ok(Arc::new(crate::fs::FileSystemRepository::new(path)) as Arc<dyn Repository>),
                    Uri::Http(_) => {
                        #[cfg(feature = "http")]
                        {
                            Ok(Arc::new(crate::http::HttpRepository::new(uri.clone())) as Arc<dyn Repository>)
                        }
                        #[cfg(not(feature = "http"))]
                        {
                            Err(nim_error::Diagnostic::message("HTTP support is disabled"))
                        }
                    }
                },
            }
        })
    }
}
