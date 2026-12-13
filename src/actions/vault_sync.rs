use crate::actions::daily_reminder;
use crate::config::VaultConfig;
use crate::models::{AutomationRun, AutomationTrigger, record_run};
use crate::vault::{GitIdentity, Vault, VaultError, git_sync};

/// Run `vault::git::git_sync` inside an `automation_runs` record and send a Telegram alert on git failure.
pub async fn run(vault: &Vault, identity: &GitIdentity, trigger: AutomationTrigger) -> laravel::Result<AutomationRun> {
    let mut git_failed_detail: Option<String> = None;

    let res = record_run("vault:sync", trigger, || async {
        match git_sync(vault, identity).await {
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

/// Convenience helper constructing `Vault` and `GitIdentity` from `VaultConfig`.
pub async fn run_from_config(vault_config: &VaultConfig, trigger: AutomationTrigger) -> laravel::Result<AutomationRun> {
    let vault = Vault::new(&vault_config.path)?;
    let identity = GitIdentity {
        author_name: vault_config.git_author_name.clone(),
        author_email: vault_config.git_author_email.clone(),
        committer_name: vault_config.git_committer_name.clone(),
        committer_email: vault_config.git_committer_email.clone(),
    };
    run(&vault, &identity, trigger).await
}
