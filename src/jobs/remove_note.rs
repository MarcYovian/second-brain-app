use laravel::queue::{Queueable, job};

use crate::vault::remove_note;

#[derive(Queueable)]
pub struct RemoveNote {
    pub path: String,
}

#[job(tries = 3)]
impl RemoveNote {
    async fn handle(self) -> laravel::Result<()> {
        remove_note(&self.path).await?;
        Ok(())
    }
}
