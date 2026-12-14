use laravel::inertia::{self, Props, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::http::guards::RESOLVED_VAULT_CONTEXT_KEY;
use crate::http::middleware::ResolvedVaultInfo;
use crate::models::{User, VaultRecord};

#[derive(Serialize)]
struct SharedUser {
    id: u64,
    name: String,
    email: String,
}

#[derive(Serialize)]
struct SharedAuth {
    user: Option<SharedUser>,
}

#[derive(Clone, Serialize)]
struct SharedVaultSummary {
    id: i64,
    slug: String,
    name: String,
    kind: String,
    is_default: bool,
    notify_telegram: bool,
    archived_at: Option<Timestamp>,
}

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        let vaults: Vec<SharedVaultSummary> = match &user {
            Some(u) => VaultRecord::query()
                .filter(VaultRecord::user_id.eq(u.id) & VaultRecord::archived_at.is_null())
                .order_by(VaultRecord::is_default.desc())
                .order_by(VaultRecord::id.asc())
                .get()
                .await?
                .into_iter()
                .map(|v| SharedVaultSummary {
                    id: v.id,
                    slug: v.slug,
                    name: v.name,
                    kind: v.kind,
                    is_default: v.is_default,
                    notify_telegram: v.notify_telegram,
                    archived_at: v.archived_at,
                })
                .collect(),
            None => Vec::new(),
        };

        let auth = SharedAuth {
            user: user.map(|u| SharedUser {
                id: u.id,
                name: u.name,
                email: u.email,
            }),
        };

        let path = request.path().to_string();
        let vaults_for_current = vaults.clone();
        let current_vault = inertia::lazy(async move || {
            if !path.starts_with("/v/") {
                return None;
            }
            laravel::context::get_hidden::<ResolvedVaultInfo>(RESOLVED_VAULT_CONTEXT_KEY)
                .and_then(|info| vaults_for_current.into_iter().find(|v| v.id == info.id))
        });

        Ok(props! {
            name => laravel::config().app.name.clone(),
            auth => auth,
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
            vaults => vaults,
            currentVault => current_vault,
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
