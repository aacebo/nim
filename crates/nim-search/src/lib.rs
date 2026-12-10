mod searxng;
mod types;

pub use searxng::*;
pub use types::*;

pub trait Search: Send + Sync {
    fn search<'a>(&'a self, q: Query) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<QueryResponse>> + Send + 'a>>;
}
