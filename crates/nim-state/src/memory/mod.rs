mod create;
mod delete;
mod find;
mod find_by_artifact_id;
mod find_by_chat_id;
mod find_by_id;
mod find_by_relation_id;
mod link;
mod relate;
mod unlink;
mod unrelate;
mod update;

pub use create::*;
pub use update::*;

use nim_store::{PgPool, Storage};

#[derive(Copy, Clone)]
pub struct MemoryService<'a> {
    storage: Storage<'a>,
}

impl<'a> MemoryService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self {
            storage: Storage::new(pool),
        }
    }
}
