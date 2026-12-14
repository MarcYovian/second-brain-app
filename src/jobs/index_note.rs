use laravel::queue::{Queueable, job};

use crate::vault::index_single_note;

use super::{default_vault_id, resolve_job_vault_context};

#[derive(Queueable, serde::Deserialize)]
pub struct IndexNote {
    #[serde(default = "default_vault_id")]
    pub vault_id: i64,
    pub path: String,
}

#[job(tries = 3)]
impl IndexNote {
    async fn handle(self) -> laravel::Result<()> {
        let ctx = resolve_job_vault_context(self.vault_id).await?;
        index_single_note(&ctx, &self.path, false).await?;
        Ok(())
    }
}
