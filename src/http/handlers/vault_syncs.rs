use laravel::config::Section;
use laravel::inertia;
use laravel::prelude::*;

use crate::config::VaultConfig;
use crate::vault::{GitIdentity, Vault, git_sync};

pub async fn store(vault_config: Section<VaultConfig>) -> laravel::Result<Redirect> {
    let vault = match Vault::new(&vault_config.path) {
        Ok(v) => v,
        Err(err) => {
            inertia::flash("toast", format!("Vault sync skipped: {err}"))?;
            return Ok(Redirect::back());
        }
    };

    let identity = GitIdentity {
        author_name: vault_config.git_author_name.clone(),
        author_email: vault_config.git_author_email.clone(),
        committer_name: vault_config.git_committer_name.clone(),
        committer_email: vault_config.git_committer_email.clone(),
    };

    match git_sync(&vault, &identity).await {
        Ok(result) => {
            inertia::flash("toast", format!("Vault synced: {}", result.summary))?;
        }
        Err(err) => {
            inertia::flash("toast", format!("Vault sync skipped: {err}"))?;
        }
    }

    Ok(Redirect::back())
}
