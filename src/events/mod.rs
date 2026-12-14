use laravel::event::Event;

#[derive(Event)]
pub struct NoteWritten {
    pub vault_id: i64,
    pub path: String,
}

#[derive(Event)]
pub struct NoteDeleted {
    pub vault_id: i64,
    pub path: String,
}
