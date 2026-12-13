use laravel::console::{Console, command};

use crate::actions::vault_lint as vault_lint_action;
use crate::config::VaultConfig;
use crate::models::AutomationTrigger;
use crate::vault::Vault;

/// Lint the vault for frontmatter, missing INDEX.md, broken links, orphans, and stale projects.
#[command("vault:lint")]
pub async fn vault_lint(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let vault_path = laravel::config().section::<VaultConfig>().path.clone();
    let vault = Vault::new(&vault_path)?;
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let run = vault_lint_action::run(&vault, trigger).await?;

    console.line(&run.summary);
    console.success("Vault lint completed.");

    Ok(())
}
