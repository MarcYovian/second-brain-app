use laravel::event::{Event, listener};

use crate::events::{NoteDeleted, NoteWritten};
use crate::jobs::{IndexNote, RemoveNote};

#[listener]
pub async fn queue_index_note(event: Event<NoteWritten>) -> laravel::Result<()> {
    IndexNote {
        vault_id: event.vault_id,
        path: event.path.clone(),
    }
    .dispatch()
    .await?;

    Ok(())
}

#[listener]
pub async fn queue_remove_note(event: Event<NoteDeleted>) -> laravel::Result<()> {
    RemoveNote {
        vault_id: event.vault_id,
        path: event.path.clone(),
    }
    .dispatch()
    .await?;

    Ok(())
}
