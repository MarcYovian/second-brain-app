use laravel::inertia;
use laravel::prelude::*;

use crate::jobs::RebuildIndex;

pub async fn store() -> laravel::Result<Redirect> {
    (RebuildIndex { force: false }).dispatch().await?;
    inertia::flash("toast", "Vault index rebuild queued.")?;
    Ok(Redirect::back())
}
