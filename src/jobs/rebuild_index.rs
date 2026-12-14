use laravel::queue::{Queueable, job};

use crate::config::VaultConfig;
use crate::vault::{VaultContext, index_full_vault};

#[derive(Queueable)]
pub struct RebuildIndex {
    #[serde(default)]
    pub force: bool,
}

#[job(tries = 3)]
impl RebuildIndex {
    async fn handle(self) -> laravel::Result<()> {
        let vault_config = laravel::config().section::<VaultConfig>().clone();
        let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
        index_full_vault(&ctx, self.force).await?;
        Ok(())
    }
}
