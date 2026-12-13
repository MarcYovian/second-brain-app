use laravel::console::{Console, command};

use crate::actions::daily_reminder;
use crate::models::AutomationTrigger;

/// Build and send the daily briefing reminder via Telegram.
#[command("reminder:send")]
pub async fn reminder_send(
    /// Mark this run as manually triggered.
    #[arg(long)]
    manual: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    let trigger = AutomationTrigger::from_manual_flag(manual);
    let run = daily_reminder::run(trigger).await?;

    console.line(&run.summary);
    console.success("Daily reminder run recorded.");

    Ok(())
}
