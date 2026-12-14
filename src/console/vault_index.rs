use laravel::console::{Console, command};

use crate::vault::index_full_vault;

use super::run_for_vaults;

/// Rebuild or incrementally synchronize the vault markdown index in PostgreSQL.
#[command("vault:index")]
pub async fn vault_index(
    /// Re-index every markdown file even when its content hash is unchanged.
    #[arg(long)]
    force: bool,
    /// Target a single active vault by slug (defaults to all active vaults).
    #[arg(long)]
    vault: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let status = run_for_vaults(
        vault.as_deref(),
        false,
        "No active vaults configured.",
        console,
        |ctx| async move {
            let summary = index_full_vault(&ctx, force).await?;
            Ok(vec![format!(
                "[{}] Indexed: {}, Skipped: {}, Removed: {}, Chunks: {}, Links: {}, Tasks: {}",
                ctx.slug(),
                summary.indexed,
                summary.skipped,
                summary.removed,
                summary.chunks,
                summary.links,
                summary.tasks
            )])
        },
    )
    .await?;

    if status == 0 {
        console.success("Vault index synchronized.");
    }

    Ok(status)
}
