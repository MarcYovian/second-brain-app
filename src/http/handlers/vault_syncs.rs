use laravel::axum::Extension;
use laravel::inertia;
use laravel::prelude::*;

use crate::vault::{VaultContext, git_sync};

pub async fn store(Extension(ctx): Extension<VaultContext>) -> laravel::Result<Redirect> {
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
