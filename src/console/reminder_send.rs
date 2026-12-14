use laravel::console::{Console, command};

use crate::actions::daily_reminder;
use crate::models::AutomationTrigger;

use super::run_for_vaults;

/// Build and send the daily briefing reminder via Telegram.
#[command("reminder:send")]
pub async fn reminder_send(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    /// Target a single active vault by slug (defaults to all active vaults with notify_telegram enabled).
    #[arg(long)]
    vault: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let only_notify_telegram = vault.is_none();
    let status = run_for_vaults(
        vault.as_deref(),
        only_notify_telegram,
        "No active vaults have Telegram notifications enabled.",
        console,
        |ctx| async move {
            let run = daily_reminder::run(&ctx, trigger).await?;
            Ok(vec![format!("[{}] {}", ctx.slug(), run.summary)])
        },
    )
    .await?;

    if status == 0 {
        console.success("Daily reminder run recorded.");
    }

    Ok(status)
}
