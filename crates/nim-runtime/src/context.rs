#[derive(Copy, Clone)]
pub struct Context<'a> {
    context: &'a nim_ai::Context<'a>,
}

impl<'a> Context<'a> {
    pub fn new(context: &'a nim_ai::Context) -> Self {
        Self { context }
    }
}

impl<'a> std::ops::Deref for Context<'a> {
    type Target = nim_ai::Context<'a>;

    fn deref(&self) -> &Self::Target {
        self.context
    }
}
