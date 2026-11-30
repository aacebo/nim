use crate::{
    Context,
    types::{TextOutput, Word},
};

pub trait Split: Send + Sync {
    fn split<'a>(
        &'a self,
        ctx: &'a Context<'_>,
        input: &'a str,
        options: SplitOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<TextOutput>>> + Send + 'a>>;

    fn split_delimited<'a>(
        &'a self,
        ctx: &'a Context<'_>,
        input: &'a str,
        options: SplitOptions,
    ) -> std::pin::Pin<Box<dyn Future<Output = nim_error::Result<Vec<Word>>> + Send + 'a>>;
}

#[derive(Debug, Default, Copy, Clone, PartialEq)]
pub struct SplitOptions {
    /// max number of generated splits
    pub max_length: Option<usize>,
}
