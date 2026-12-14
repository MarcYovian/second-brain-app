use laravel::console::{Console, command};

use crate::actions::vault_lint as vault_lint_action;
use crate::models::AutomationTrigger;

use super::run_for_vaults;

/// Lint the vault for frontmatter, missing INDEX.md, broken links, orphans, and stale projects.
#[command("vault:lint")]
pub async fn vault_lint(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    /// Target a single active vault by slug (defaults to all active vaults).
    #[arg(long)]
    vault: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let status = run_for_vaults(
        vault.as_deref(),
        false,
        "No active vaults configured.",
        console,
        |ctx| async move {
            let run = vault_lint_action::run(&ctx, trigger).await?;
            Ok(vec![format!("[{}] {}", ctx.slug(), run.summary)])
        },
    )
    .await?;

    if status == 0 {
        console.success("Vault lint completed.");
    }

    Ok(status)
}
