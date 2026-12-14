use laravel::queue::{Queueable, job};

use crate::vault::index_full_vault;

use super::{default_vault_id, resolve_job_vault_context};

#[derive(Queueable, serde::Deserialize)]
pub struct RebuildIndex {
    #[serde(default = "default_vault_id")]
    pub vault_id: i64,
    #[serde(default)]
    pub force: bool,
}

#[job(tries = 3)]
impl RebuildIndex {
    async fn handle(self) -> laravel::Result<()> {
        let ctx = resolve_job_vault_context(self.vault_id).await?;
        index_full_vault(&ctx, self.force).await?;
        Ok(())
    }
}
