use crate::Context;

#[derive(Copy, Clone)]
pub struct ToolContext<'a> {
    name: &'a str,
    context: &'a Context<'a>,
}

impl<'a> ToolContext<'a> {
    pub fn new(name: &'a str, context: &'a Context) -> Self {
        Self { name, context }
    }

    pub fn name(&self) -> &str {
        self.name
    }
}

impl<'a> std::ops::Deref for ToolContext<'a> {
    type Target = Context<'a>;

    fn deref(&self) -> &Self::Target {
        self.context
    }
}
