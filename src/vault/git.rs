use std::fs::{File, TryLockError};

use laravel::process::Process;
use laravel::time::Dates;
use serde::Serialize;

use super::path::{Vault, VaultError};

const SYNC_LOCK_FILE: &str = ".git_sync.lock";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitIdentity {
    pub author_name: String,
    pub author_email: String,
    pub committer_name: String,
    pub committer_email: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GitSyncResult {
    pub committed: bool,
    pub pushed: bool,
    pub commit_message: Option<String>,
    pub summary: String,
}

/// Exclusive advisory file lock for vault git sync operations.
pub struct SyncLock {
    _file: File,
}

/// Acquire an exclusive non-blocking lock on `.git_sync.lock` in the vault root.
pub fn acquire_sync_lock(vault: &Vault) -> Result<SyncLock, VaultError> {
    let file = vault.open_lock_file(SYNC_LOCK_FILE)?;
    match file.try_lock() {
        Ok(()) => Ok(SyncLock { _file: file }),
        Err(TryLockError::WouldBlock) => Err(VaultError::LockFailed(
            "git sync lock is already held by another process".into(),
        )),
        Err(TryLockError::Error(err)) => Err(VaultError::LockFailed(err.to_string())),
    }
}

/// Synchronize the vault git repository: status -> fetch -> pull --rebase -> add -A -> commit -> push.
pub async fn git_sync(vault: &Vault, identity: &GitIdentity) -> Result<GitSyncResult, VaultError> {
    let _lock = acquire_sync_lock(vault)?;

    // 1. Verify git repository via `git status --porcelain`.
    run_git(vault, ["status", "--porcelain"]).await?;

    // Check if any remote is configured.
    let remotes = run_git(vault, ["remote"]).await?;
    let has_remote = !remotes.trim().is_empty();

    // 2. Fetch and rebase onto upstream if remote and tracking branch exist.
    let mut has_upstream = false;
    if has_remote {
        run_git(vault, ["fetch"]).await?;

        let upstream_check = Process::new(["git", "rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"])
            .path(vault.root())
            .run()
            .await
            .map_err(|err| VaultError::GitFailed(err.to_string()))?;

        if upstream_check.successful() {
            has_upstream = true;
            let pull_res = Process::new(["git", "pull", "--rebase", "--autostash"])
                .path(vault.root())
                .run()
                .await
                .map_err(|err| VaultError::GitFailed(err.to_string()))?;

            if pull_res.failed() {
                abort_rebase_if_active(vault).await;
                let detail = if pull_res.error_output().trim().is_empty() {
                    pull_res.output().into_owned()
                } else {
                    pull_res.error_output().into_owned()
                };
                return Err(VaultError::GitFailed(format!(
                    "git pull --rebase failed (aborted): {}",
                    detail.trim()
                )));
            }
        }
    }

    // 3. Stage all changes (excluding the advisory lock file) and commit if anything is staged.
    run_git(vault, ["add", "-A", "--", ".", ":!.git_sync.lock"]).await?;
    let staged = run_git(vault, ["diff", "--cached", "--name-only"]).await?;

    let mut committed = false;
    let mut commit_message = None;

    if !staged.trim().is_empty() {
        let msg = format!("vault: sync {}", laravel::now().format("%Y-%m-%d %H:%M:%S UTC"));
        let commit_res = Process::new(["git", "commit", "-m", &msg])
            .path(vault.root())
            .envs([
                ("GIT_AUTHOR_NAME", identity.author_name.as_str()),
                ("GIT_AUTHOR_EMAIL", identity.author_email.as_str()),
                ("GIT_COMMITTER_NAME", identity.committer_name.as_str()),
                ("GIT_COMMITTER_EMAIL", identity.committer_email.as_str()),
            ])
            .run()
            .await
            .map_err(|err| VaultError::GitFailed(err.to_string()))?;

        commit_res
            .ensure_successful()
            .map_err(|err| VaultError::GitFailed(err.to_string()))?;

        committed = true;
        commit_message = Some(msg);
    }

    // 4. Push to remote if configured.
    let mut pushed = false;
    if has_remote {
        if has_upstream {
            run_git(vault, ["push"]).await?;
        } else {
            let branch = run_git(vault, ["rev-parse", "--abbrev-ref", "HEAD"]).await?;
            let branch_name = branch.trim();
            run_git(vault, ["push", "-u", "origin", branch_name]).await?;
        }
        pushed = true;
    }

    let summary = match (committed, pushed) {
        (true, true) => "committed local changes and pushed to remote".to_string(),
        (true, false) => "committed local changes (no remote configured)".to_string(),
        (false, true) => "working tree clean, synced with remote".to_string(),
        (false, false) => "working tree clean (no remote configured)".to_string(),
    };

    Ok(GitSyncResult {
        committed,
        pushed,
        commit_message,
        summary,
    })
}

async fn run_git<const N: usize>(vault: &Vault, args: [&str; N]) -> Result<String, VaultError> {
    let mut argv = Vec::with_capacity(N + 1);
    argv.push("git");
    argv.extend_from_slice(&args);

    let res = Process::new(argv)
        .path(vault.root())
        .run()
        .await
        .map_err(|err| VaultError::GitFailed(err.to_string()))?;

    let checked = res
        .ensure_successful()
        .map_err(|err| VaultError::GitFailed(err.to_string()))?;

    Ok(checked.output().into_owned())
}

async fn abort_rebase_if_active(vault: &Vault) {
    let rebase_merge = vault.root().join(".git/rebase-merge");
    let rebase_apply = vault.root().join(".git/rebase-apply");
    if rebase_merge.exists() || rebase_apply.exists() {
        let _ = Process::new(["git", "rebase", "--abort"])
            .path(vault.root())
            .run()
            .await;
    }
}
