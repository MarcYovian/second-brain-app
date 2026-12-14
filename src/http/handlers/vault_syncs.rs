use laravel::config::Section;
use laravel::inertia;
use laravel::prelude::*;

use crate::config::VaultConfig;
use crate::vault::{VaultContext, git_sync};

pub async fn store(vault_config: Section<VaultConfig>) -> laravel::Result<Redirect> {
    let ctx = match VaultContext::resolve_default_legacy(&vault_config).await {
        Ok(ctx) => ctx,
        Err(err) => {
            inertia::flash("toast", format!("Vault sync skipped: {err}"))?;
            return Ok(Redirect::back());
        }
    };

    match git_sync(ctx.fs(), ctx.git_identity()).await {
        Ok(result) => {
            inertia::flash("toast", format!("Vault synced: {}", result.summary))?;
        }
        Err(err) => {
            inertia::flash("toast", format!("Vault sync skipped: {err}"))?;
        }
    }

    Ok(Redirect::back())
}
