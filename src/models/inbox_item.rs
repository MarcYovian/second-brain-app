use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::Note;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum InboxItemStatus {
    Pending,
    Synthesized,
    Skipped,
}

#[model(table = "inbox_items")]
pub struct InboxItem {
    pub id: i64,
    pub vault_id: i64,
    pub note_id: i64,
    #[default]
    pub status: InboxItemStatus,
    pub synthesized_into: Option<String>,
    pub processed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub note: BelongsTo<Note>,
}
