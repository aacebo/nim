mod artifacts;
mod messages;

pub trait Transform<T> {
    type Error;
    type Context;

    fn transform<'a>(
        &'a self,
        ctx: &'a Self::Context,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<T>> + Send + 'a>>;
}
