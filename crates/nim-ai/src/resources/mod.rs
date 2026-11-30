mod asset;
pub mod cache;
mod format;
mod resource;
mod uri;

use std::path::Path;

pub use asset::{Asset, AssetData, AssetDirectory, AssetFile};
pub use format::Format;
pub use resource::Resource;
pub use uri::Uri;

use crate::models::ModelId;

pub trait Repository: Send + Sync {
    fn exists<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = bool> + Send + 'a>>;
    fn get<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Asset>> + Send + 'a>>;
    fn read<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<AssetData>> + Send + 'a>>;
    fn resolve<'a>(&'a self, path: &'a Path) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Resource>> + Send + 'a>>;
}

pub trait DataSource: Send + Sync {
    fn load<'a>(
        &'a self,
        id: &'a ModelId,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<std::sync::Arc<dyn Repository>>> + Send + 'a>>;
}
