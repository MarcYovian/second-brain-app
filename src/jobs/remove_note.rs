use laravel::queue::{Queueable, job};

use crate::vault::remove_note;

use super::{default_vault_id, resolve_job_vault_context};

#[derive(Queueable, serde::Deserialize)]
pub struct RemoveNote {
    #[serde(default = "default_vault_id")]
    pub vault_id: i64,
    pub path: String,
}

#[job(tries = 3)]
impl RemoveNote {
    async fn handle(self) -> laravel::Result<()> {
        let ctx = resolve_job_vault_context(self.vault_id).await?;
        remove_note(&ctx, &self.path).await?;
        Ok(())
    }
}
