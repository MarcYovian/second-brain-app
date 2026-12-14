mod generate_weekly_review;
mod index_note;
mod rebuild_index;
mod remove_note;
mod synthesize_inbox;

use std::future::Future;

pub use generate_weekly_review::GenerateWeeklyReview;
pub use index_note::IndexNote;
pub use rebuild_index::RebuildIndex;
pub use remove_note::RemoveNote;
pub use synthesize_inbox::SynthesizeInbox;

use crate::config::VaultConfig;
use crate::models::{AutomationTrigger, VaultRecord};
use crate::vault::VaultContext;

pub(crate) fn default_vault_id() -> i64 {
    0
}

/// Resolve an active `VaultContext` from an explicit `vault_id`, or fall back to the
/// default active vault when `vault_id <= 0` (legacy queued job payloads).
pub(crate) async fn resolve_job_vault_context(vault_id: i64) -> laravel::Result<VaultContext> {
    let vault_config = laravel::config().section::<VaultConfig>().clone();
    let record = if vault_id > 0 {
        VaultRecord::find(vault_id)
            .await?
            .filter(|rec| rec.archived_at.is_none())
            .ok_or_else(|| laravel::Error::msg(format!("active vault {vault_id} not found")))?
    } else {
        VaultRecord::default_active()
            .await?
            .ok_or_else(|| laravel::Error::msg("no active default vault configured; run vault:create or vault:adopt"))?
    };

    Ok(VaultContext::from_record(
        &record,
        vec!["*".to_string()],
        &vault_config,
    )?)
}

/// Run an automation job either for a specific vault (`vault_id > 0`), for all active vaults
/// sequentially when triggered by schedule with `vault_id <= 0`, or for the default active vault.
pub(crate) async fn run_automation_job<F, Fut>(
    vault_id: i64,
    trigger: AutomationTrigger,
    job_name: &str,
    mut op: F,
) -> laravel::Result<()>
where
    F: FnMut(VaultContext, AutomationTrigger) -> Fut,
    Fut: Future<Output = laravel::Result<()>>,
{
    if vault_id <= 0 && trigger == AutomationTrigger::Schedule {
        let vault_config = laravel::config().section::<VaultConfig>().clone();
        let vaults = VaultRecord::list_active().await?;
        if vaults.is_empty() {
            tracing::info!(job = job_name, "no active vaults configured; skipping scheduled run");
            return Ok(());
        }

        let mut errors = Vec::new();
        for record in vaults {
            let ctx = match VaultContext::from_record(&record, vec!["*".to_string()], &vault_config) {
                Ok(ctx) => ctx,
                Err(err) => {
                    tracing::error!(
                        job = job_name,
                        vault_id = record.id,
                        slug = %record.slug,
                        %err,
                        "failed to open vault context"
                    );
                    errors.push(format!("{}: {err}", record.slug));
                    continue;
                }
            };

            if let Err(err) = op(ctx, trigger).await {
                tracing::error!(
                    job = job_name,
                    vault_id = record.id,
                    slug = %record.slug,
                    %err,
                    "scheduled job failed for vault"
                );
                errors.push(format!("{}: {err}", record.slug));
            }
        }

        if !errors.is_empty() {
            return Err(laravel::Error::msg(format!(
                "{job_name} failed for vault(s): {}",
                errors.join("; ")
            )));
        }

        return Ok(());
    }

    let ctx = resolve_job_vault_context(vault_id).await?;
    op(ctx, trigger).await
}
