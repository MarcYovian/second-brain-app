use laravel::console::{Console, command};

use crate::actions::daily_reminder;
use crate::config::VaultConfig;
use crate::models::AutomationTrigger;
use crate::vault::VaultContext;

/// Build and send the daily briefing reminder via Telegram.
#[command("reminder:send")]
pub async fn reminder_send(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let run = daily_reminder::run(&ctx, trigger).await?;

    console.line(&run.summary);
    console.success("Daily reminder run recorded.");

    Ok(())
}
