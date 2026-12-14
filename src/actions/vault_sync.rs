use crate::actions::daily_reminder;
use crate::config::VaultConfig;
use crate::models::{AutomationRun, AutomationTrigger};
use crate::vault::{VaultContext, VaultError, git_sync, scope};

/// Run `vault::git::git_sync` inside an `automation_runs` record and send a Telegram alert on git failure.
pub async fn run(ctx: &VaultContext, trigger: AutomationTrigger) -> laravel::Result<AutomationRun> {
    let mut git_failed_detail: Option<String> = None;

    let res = scope::record_vault_run(ctx, "vault:sync", trigger, || async {
        match git_sync(ctx.fs(), ctx.git_identity()).await {
            Ok(sync_result) => {
                let output = match &sync_result.commit_message {
                    Some(msg) => format!("{}\nCommit: {msg}", sync_result.summary),
                    None => sync_result.summary.clone(),
                };
                Ok((sync_result.summary, output))
            }
            Err(VaultError::GitFailed(detail)) => {
                git_failed_detail = Some(detail.clone());
                Err(VaultError::GitFailed(detail).into())
            }
            Err(err) => Err(err.into()),
        }
    })
    .await;

    if let Some(detail) = git_failed_detail {
        let alert = format!("Vault sync failed (conflict or git error): {detail}");
        let _ = daily_reminder::send_telegram_message(&alert).await;
    }

    res
}

/// Temporary Wave 1 helper resolving the default vault from `VaultConfig`.
pub async fn run_from_config(vault_config: &VaultConfig, trigger: AutomationTrigger) -> laravel::Result<AutomationRun> {
    let ctx = VaultContext::resolve_default_legacy(vault_config).await?;
    run(&ctx, trigger).await
}
