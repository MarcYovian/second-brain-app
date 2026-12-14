use laravel::console::{Console, command};

use crate::actions::vault_lint as vault_lint_action;
use crate::config::VaultConfig;
use crate::models::AutomationTrigger;
use crate::vault::VaultContext;

/// Lint the vault for frontmatter, missing INDEX.md, broken links, orphans, and stale projects.
#[command("vault:lint")]
pub async fn vault_lint(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let run = vault_lint_action::run(&ctx, trigger).await?;

    console.line(&run.summary);
    console.success("Vault lint completed.");

    Ok(())
}
