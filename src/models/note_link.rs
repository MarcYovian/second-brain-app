use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::Note;

#[model]
pub struct NoteLink {
    pub id: i64,
    pub vault_id: i64,
    pub source_note_id: i64,
    pub target_path: String,
    pub target_note_id: Option<i64>,
    pub line: i32,
    pub context: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "source_note_id")]
    pub source_note: BelongsTo<Note>,
    #[belongs_to(foreign_key = "target_note_id")]
    pub target_note: BelongsTo<Option<Note>>,
}
