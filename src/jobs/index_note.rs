use laravel::queue::{Queueable, job};

use crate::config::VaultConfig;
use crate::vault::{Vault, index_single_note};

#[derive(Queueable)]
pub struct IndexNote {
    pub path: String,
}

#[job(tries = 3)]
impl IndexNote {
    async fn handle(self) -> laravel::Result<()> {
        let vault_path = laravel::config().section::<VaultConfig>().path.clone();
        let vault = Vault::new(&vault_path)?;
        index_single_note(&vault, &self.path, false).await?;
        Ok(())
    }
}
