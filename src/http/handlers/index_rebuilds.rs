use laravel::axum::Extension;
use laravel::inertia;
use laravel::prelude::*;

use crate::jobs::RebuildIndex;
use crate::vault::VaultContext;

pub async fn store(Extension(_ctx): Extension<VaultContext>) -> laravel::Result<Redirect> {
    (RebuildIndex { force: false }).dispatch().await?;
    inertia::flash("toast", "Vault index rebuild queued.")?;
    Ok(Redirect::back())
}
