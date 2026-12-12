use laravel::queue::{Queueable, job};

use crate::config::VaultConfig;
use crate::vault::{Vault, index_full_vault};

#[derive(Queueable)]
pub struct RebuildIndex {
    #[serde(default)]
    pub force: bool,
}

#[job(tries = 3)]
impl RebuildIndex {
    async fn handle(self) -> laravel::Result<()> {
        let vault_path = laravel::config().section::<VaultConfig>().path.clone();
        let vault = Vault::new(&vault_path)?;
        index_full_vault(&vault, self.force).await?;
        Ok(())
    }
}
