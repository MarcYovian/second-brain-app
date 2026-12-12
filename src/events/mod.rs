use laravel::event::Event;

#[derive(Event)]
pub struct NoteWritten {
    pub path: String,
}

#[derive(Event)]
pub struct NoteDeleted {
    pub path: String,
}
