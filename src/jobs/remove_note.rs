use laravel::queue::{Queueable, job};

use crate::config::VaultConfig;
use crate::vault::{VaultContext, remove_note};

#[derive(Queueable)]
pub struct RemoveNote {
    pub path: String,
}

#[job(tries = 3)]
impl RemoveNote {
    async fn handle(self) -> laravel::Result<()> {
        let vault_config = laravel::config().section::<VaultConfig>().clone();
        let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
        remove_note(&ctx, &self.path).await?;
        Ok(())
    }
}
