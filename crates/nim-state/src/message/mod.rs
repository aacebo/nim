mod create;
mod create_annotation;
mod delete;
mod delete_annotation;
mod find_annotation;
mod find_annotation_by_content;
mod find_annotations;
mod find_by_chat_id;
mod find_by_id;
mod find_by_reply_to_id;
mod find_history;
mod find_last_message;
mod link;
mod unlink;
mod update;
mod update_annotation;

pub use create::*;
pub use create_annotation::*;
pub use update::*;
pub use update_annotation::*;

use nim_store::{PgPool, Storage};

#[derive(Copy, Clone)]
pub struct MessageService<'a> {
    storage: Storage<'a>,
}

impl<'a> MessageService<'a> {
    pub fn new(pool: &'a PgPool) -> Self {
        Self {
            storage: Storage::new(pool),
        }
    }
}
