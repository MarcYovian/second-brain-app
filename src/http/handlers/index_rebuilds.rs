use laravel::axum::Extension;
use laravel::inertia;
use laravel::prelude::*;

use crate::jobs::RebuildIndex;
use crate::vault::VaultContext;

pub async fn store(Extension(ctx): Extension<VaultContext>) -> laravel::Result<Redirect> {
    (RebuildIndex {
        vault_id: ctx.id(),
        force: false,
    })
    .dispatch()
    .await?;
    inertia::flash("toast", "Vault index rebuild queued.")?;
    Ok(Redirect::back())
}
