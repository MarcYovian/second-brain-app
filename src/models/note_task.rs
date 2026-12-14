use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::{Timestamp, civil::Date};
use serde::{Deserialize, Serialize};

use crate::models::Note;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Todo,
    InProgress,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    High,
    Medium,
    Low,
}

#[model]
pub struct NoteTask {
    pub id: i64,
    pub vault_id: i64,
    pub note_id: i64,
    pub line: i32,
    pub text: String,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    pub due_on: Option<Date>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub note: BelongsTo<Note>,
}
