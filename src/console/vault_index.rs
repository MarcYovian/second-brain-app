use laravel::console::{Console, command};

use crate::config::VaultConfig;
use crate::vault::{VaultContext, index_full_vault};

/// Rebuild or incrementally synchronize the vault markdown index in PostgreSQL.
#[command("vault:index")]
pub async fn vault_index(
    /// Re-index every markdown file even when its content hash is unchanged.
    #[arg(long)]
    force: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;

    let summary = index_full_vault(&ctx, force).await?;

    console.line(format!(
        "Indexed: {}, Skipped: {}, Removed: {}, Chunks: {}, Links: {}, Tasks: {}",
        summary.indexed, summary.skipped, summary.removed, summary.chunks, summary.links, summary.tasks
    ));
    console.success("Vault index synchronized.");

    Ok(())
}
