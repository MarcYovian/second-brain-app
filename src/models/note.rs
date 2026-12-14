use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::{NoteChunk, NoteLink, NoteTask, VaultRecord};

#[model]
pub struct Note {
    pub id: i64,
    pub vault_id: i64,
    pub path: String,
    pub title: String,
    pub folder: String,
    pub frontmatter: serde_json::Value,
    pub tags: serde_json::Value,
    pub content_hash: String,
    pub modified_at: Timestamp,
    pub indexed_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to(foreign_key = "vault_id")]
    pub vault: BelongsTo<VaultRecord>,
    #[has_many]
    pub chunks: HasMany<NoteChunk>,
    #[has_many(foreign_key = "source_note_id")]
    pub links: HasMany<NoteLink>,
    #[has_many(foreign_key = "target_note_id")]
    pub backlinks: HasMany<NoteLink>,
    #[has_many]
    pub tasks: HasMany<NoteTask>,
}

#[factory(Note)]
pub struct NoteFactory;

impl NoteFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Note> {
        let slug = fake.unique().slug();

        create!(Note {
            vault_id: 0,
            path: format!("02_wiki/{slug}.md"),
            title: fake.sentence(),
            folder: "02_wiki",
            frontmatter: serde_json::json!({}),
            tags: serde_json::json!([]),
            content_hash: fake.alphanumeric(64),
            modified_at: laravel::now(),
            indexed_at: laravel::now(),
        })
    }

    pub fn in_vault(self, vault_id: i64) -> Self {
        self.state(move |note, _| note.vault_id(vault_id))
    }
}
