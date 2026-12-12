use laravel::console::{Console, command};

use crate::config::VaultConfig;
use crate::vault::{Vault, index_full_vault};

/// Rebuild or incrementally synchronize the vault markdown index in PostgreSQL.
#[command("vault:index")]
pub async fn vault_index(
    /// Re-index every markdown file even when its content hash is unchanged.
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let vault_path = laravel::config().section::<VaultConfig>().path.clone();
    let vault = Vault::new(&vault_path)?;

    let summary = index_full_vault(&vault, force).await?;

    console.line(format!(
        "Indexed: {}, Skipped: {}, Removed: {}, Chunks: {}, Links: {}, Tasks: {}",
        summary.indexed, summary.skipped, summary.removed, summary.chunks, summary.links, summary.tasks
    ));
    console.success("Vault index synchronized.");

    Ok(())
}
