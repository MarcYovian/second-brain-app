mod audit_prune;
mod inbox_synthesize;
mod inspire;
mod reminder_send;
mod review_weekly;
mod token_create;
mod user_create;
mod vault_create;
mod vault_index;
mod vault_lint;
mod vault_search;
mod vault_sync;
mod vault_watch;

use std::future::Future;

use laravel::console::Console;
use laravel::schedule::{self, Schedule, Weekday};

use crate::config::VaultConfig;
use crate::jobs::{GenerateWeeklyReview, SynthesizeInbox};
use crate::models::VaultRecord;
use crate::vault::VaultContext;

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.use_cache("database");

    schedule
        .command("reminder:send")
        .daily_at("01:00")
        .without_overlapping();
    schedule.command("audit:prune").daily_at("02:00").without_overlapping();
    schedule
        .command("vault:index")
        .cron("0 */6 * * *")
        .without_overlapping();
    schedule.command("vault:sync").daily_at("16:00").without_overlapping();
    schedule.command("vault:lint").daily_at("20:00").without_overlapping();
    schedule
        .job(SynthesizeInbox {
            vault_id: 0,
            trigger: "schedule".to_string(),
        })
        .name("inbox:synthesize")
        .hourly()
        .without_overlapping();
    schedule
        .job(GenerateWeeklyReview {
            vault_id: 0,
            trigger: "schedule".to_string(),
        })
        .name("review:weekly")
        .weekly_on(Weekday::Sunday, "13:00")
        .without_overlapping();
}

/// Resolve either one explicit active vault (`--vault <slug>`) or all active vaults.
///
/// Returns `Ok(None)` when `--vault` was specified but no matching active vault exists.
pub(crate) async fn resolve_target_vaults(
    vault_slug: Option<&str>,
    only_notify_telegram: bool,
    console: &mut Console,
) -> laravel::Result<Option<Vec<VaultRecord>>> {
    if let Some(raw_slug) = vault_slug {
        let slug = raw_slug.trim().to_ascii_lowercase();
        let Some(record) = VaultRecord::find_by_slug(&slug).await? else {
            console.error(format!("Active vault `{slug}` not found."));
            return Ok(None);
        };
        return Ok(Some(vec![record]));
    }

    let mut active = VaultRecord::list_active().await?;
    if only_notify_telegram {
        active.retain(|vault| vault.notify_telegram);
    }
    Ok(Some(active))
}

/// Execute an async operation sequentially across target vaults with per-vault error isolation.
///
/// If any vault fails, logs the error, continues processing remaining vaults, and returns `Ok(1)`.
pub(crate) async fn run_for_vaults<F, Fut>(
    vault_slug: Option<&str>,
    only_notify_telegram: bool,
    empty_message: &str,
    console: &mut Console,
    mut op: F,
) -> laravel::Result<u8>
where
    F: FnMut(VaultContext) -> Fut,
    Fut: Future<Output = laravel::Result<Vec<String>>>,
{
    let Some(targets) = resolve_target_vaults(vault_slug, only_notify_telegram, console).await? else {
        return Ok(1);
    };

    if targets.is_empty() {
        console.info(empty_message);
        return Ok(0);
    }

    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let mut had_error = false;

    for record in targets {
        let slug = record.slug.clone();
        let ctx = match VaultContext::from_record(&record, vec!["*".to_string()], &vault_config) {
            Ok(ctx) => ctx,
            Err(err) => {
                console.error(format!("[{slug}] Failed to open vault: {err}"));
                had_error = true;
                continue;
            }
        };

        match op(ctx).await {
            Ok(lines) => {
                for line in lines {
                    console.line(line);
                }
            }
            Err(err) => {
                console.error(format!("[{slug}] {err}"));
                had_error = true;
            }
        }
    }

    if had_error { Ok(1) } else { Ok(0) }
}
