use laravel::model::{BelongsTo, model};
use laravel::search::Searchable;
use laravel::time::Timestamp;

use crate::models::Note;

#[model(searchable(embedding(dimensions = 384)))]
pub struct NoteChunk {
    pub id: i64,
    #[search(filterable)]
    pub vault_id: i64,
    #[search(filterable)]
    pub note_id: i64,
    pub position: i32,
    #[search(weight = 3)]
    pub heading: String,
    pub breadcrumb: String,
    #[search(full_text)]
    pub content: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub note: BelongsTo<Note>,
}

impl Searchable for NoteChunk {
    fn embedding_input(&self) -> Option<String> {
        let breadcrumb = self.breadcrumb.trim();
        let content = self.content.trim();

        match (breadcrumb.is_empty(), content.is_empty()) {
            (true, true) => None,
            (false, true) => Some(breadcrumb.to_owned()),
            (true, false) => Some(content.to_owned()),
            (false, false) => Some(format!("{breadcrumb}\n\n{content}")),
        }
    }
}
