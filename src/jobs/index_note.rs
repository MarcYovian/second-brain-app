use laravel::queue::{Queueable, job};

use crate::config::VaultConfig;
use crate::vault::{VaultContext, index_single_note};

#[derive(Queueable)]
pub struct IndexNote {
    pub path: String,
}

#[job(tries = 3)]
impl IndexNote {
    async fn handle(self) -> laravel::Result<()> {
        let vault_config = laravel::config().section::<VaultConfig>().clone();
        let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
        index_single_note(&ctx, &self.path, false).await?;
        Ok(())
    }
}
