use laravel::http::middleware::Throttle;
use laravel::http::{Middleware, Next, Request, Response, StatusCode, middleware};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::config::VaultConfig;
use crate::http::guards::{RESOLVED_VAULT_CONTEXT_KEY, current_api_token_abilities, current_api_token_id};
use crate::models::{ApiTokenVault, User, VaultRecord};
use crate::vault::{HostVaultMatch, VaultContext, resolve_host_vault};

/// Request-scoped vault metadata stored in `laravel::context` hidden storage by [`ResolveVault`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedVaultInfo {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub kind: String,
    pub abilities: Vec<String>,
}

/// Resolve and authorize the `{slug}` route parameter into a request-scoped [`VaultContext`].
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolveVault;

impl Middleware for ResolveVault {
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        laravel::context::forget_hidden(RESOLVED_VAULT_CONTEXT_KEY);

        let Some(raw_slug) = request.route("slug") else {
            return Err(laravel::abort(404));
        };
        if !is_valid_slug_param(raw_slug) {
            return Err(laravel::abort(404));
        }

        let app_cfg = laravel::config();
        let vault_config = app_cfg.section::<VaultConfig>();
        match resolve_host_vault(&request.host(), vault_config).await? {
            HostVaultMatch::UnknownVaultHost => return Err(laravel::abort(404)),
            HostVaultMatch::Matched(host_vault) if host_vault.slug != raw_slug => {
                return Err(laravel::abort(404));
            }
            HostVaultMatch::Matched(_) | HostVaultMatch::PrimaryHost => {}
        }

        let Some(vault_record) = VaultRecord::find_by_slug(raw_slug).await? else {
            return Err(laravel::abort(404));
        };

        let abilities = authorize_vault_record(&request, &vault_record).await?;
        let _ctx = open_and_store_vault_context(&mut request, vault_record, abilities, vault_config)?;

        Ok(next.run(request).await)
    }
}

/// Resolve vault from the incoming `Host` header (`settings.host` / `VAULT_HOST_SUFFIX`),
/// or fall back to single-grant legacy resolution on the primary application host.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResolveHostOrLegacyVault;

impl Middleware for ResolveHostOrLegacyVault {
    async fn handle(&self, mut request: Request, next: Next) -> laravel::Result<Response> {
        laravel::context::forget_hidden(RESOLVED_VAULT_CONTEXT_KEY);

        let app_cfg = laravel::config();
        let vault_config = app_cfg.section::<VaultConfig>();
        match resolve_host_vault(&request.host(), vault_config).await? {
            HostVaultMatch::UnknownVaultHost => Err(laravel::abort(404)),
            HostVaultMatch::Matched(vault_record) => {
                let abilities = authorize_api_token_for_vault(&request, &vault_record).await?;
                open_and_store_vault_context(&mut request, *vault_record, abilities, vault_config)?;
                Ok(next.run(request).await)
            }
            HostVaultMatch::PrimaryHost => match resolve_single_grant_or_400(vault_config).await {
                Ok(ctx) => {
                    request.extensions_mut().insert(ctx);
                    Ok(next.run(request).await)
                }
                Err(resp) => Ok(resp),
            },
        }
    }
}

/// Fail closed with `404` for unknown wildcard subdomains (non-primary, non-vault hosts).
#[derive(Debug, Clone, Copy, Default)]
pub struct RejectUnknownVaultHost;

impl Middleware for RejectUnknownVaultHost {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let app_cfg = laravel::config();
        let vault_config = app_cfg.section::<VaultConfig>();
        if matches!(
            resolve_host_vault(&request.host(), vault_config).await?,
            HostVaultMatch::UnknownVaultHost
        ) {
            return Err(laravel::abort(404));
        }
        Ok(next.run(request).await)
    }
}

/// Keep Web UI routes exclusively on the primary host; on vault subdomains only `GET /` redirects.
#[derive(Debug, Clone, Copy, Default)]
pub struct RestrictWebToPrimaryHost;

impl Middleware for RestrictWebToPrimaryHost {
    async fn handle(&self, request: Request, next: Next) -> laravel::Result<Response> {
        let app_cfg = laravel::config();
        let vault_config = app_cfg.section::<VaultConfig>();
        match resolve_host_vault(&request.host(), vault_config).await? {
            HostVaultMatch::UnknownVaultHost => Err(laravel::abort(404)),
            HostVaultMatch::Matched(vault_record) => {
                if request.method().as_str().eq_ignore_ascii_case("GET") && request.path() == "/" {
                    let app_url = app_cfg.app.url.trim_end_matches('/');
                    let target = format!("{app_url}/v/{}/dashboard", vault_record.slug);
                    return Ok(Redirect::to(&target).into_response());
                }
                Err(laravel::abort(404))
            }
            HostVaultMatch::PrimaryHost => Ok(next.run(request).await),
        }
    }
}

async fn authorize_vault_record(request: &Request, vault_record: &VaultRecord) -> laravel::Result<Vec<String>> {
    if current_api_token_id().is_some() && current_api_token_abilities().is_some() {
        authorize_api_token_for_vault(request, vault_record).await
    } else if let Some(user) = request.user::<User>().await? {
        if vault_record.user_id != user.id {
            return Err(laravel::abort(404));
        }
        Ok(vec!["*".to_string()])
    } else {
        Err(laravel::abort(401))
    }
}

async fn authorize_api_token_for_vault(request: &Request, vault_record: &VaultRecord) -> laravel::Result<Vec<String>> {
    let (Some(token_id), Some(token_abilities)) = (current_api_token_id(), current_api_token_abilities()) else {
        return Err(laravel::abort(401));
    };

    if let Some(user) = request.user::<User>().await?
        && vault_record.user_id != user.id
    {
        return Err(laravel::abort(404));
    }

    let Some(grant) = ApiTokenVault::query()
        .filter(ApiTokenVault::api_token_id.eq(token_id) & ApiTokenVault::vault_id.eq(vault_record.id))
        .first()
        .await?
    else {
        // Return 404 rather than 403 to prevent vault slug enumeration.
        return Err(laravel::abort(404));
    };

    Ok(json_abilities_to_vec(&grant.abilities.unwrap_or(token_abilities)))
}

fn open_and_store_vault_context(
    request: &mut Request,
    vault_record: VaultRecord,
    abilities: Vec<String>,
    vault_config: &VaultConfig,
) -> laravel::Result<VaultContext> {
    let ctx = VaultContext::from_record(&vault_record, abilities.clone(), vault_config).map_err(|err| {
        tracing::error!(vault_slug = %vault_record.slug, error = %err, "Failed to open vault filesystem");
        laravel::Error::from(err)
    })?;

    request.extensions_mut().insert(ctx.clone());
    laravel::context::add_hidden(
        RESOLVED_VAULT_CONTEXT_KEY,
        ResolvedVaultInfo {
            id: vault_record.id,
            slug: vault_record.slug,
            name: vault_record.name,
            kind: vault_record.kind,
            abilities,
        },
    );

    Ok(ctx)
}

/// Legacy single-grant resolver for `/api/mcp` and `/api/v1/{captures,web-clips,daily-harvests}`.
///
/// Resolves the vault if the authenticated API token has exactly one active vault grant.
/// Returns `400 Bad Request` when the token has 0 or >1 active vault grants.
pub(crate) async fn resolve_single_grant_or_400(vault_config: &VaultConfig) -> Result<VaultContext, Response> {
    let (Some(token_id), Some(token_abilities)) = (current_api_token_id(), current_api_token_abilities()) else {
        return Err(ambiguous_vault_response());
    };

    let grants = ApiTokenVault::query()
        .with(ApiTokenVault::vault)
        .filter(ApiTokenVault::api_token_id.eq(token_id))
        .order_by(ApiTokenVault::vault_id.asc())
        .get()
        .await
        .map_err(|err| {
            tracing::error!(error = %err, "Failed to load token vault grants");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "message": "Failed to resolve token vault grant." })),
            )
                .into_response()
        })?;

    let mut active_grants: Vec<ApiTokenVault> = grants.into_iter().filter(|g| g.vault.archived_at.is_none()).collect();

    if active_grants.len() != 1 {
        return Err(ambiguous_vault_response());
    }

    let grant = active_grants.remove(0);
    let abilities = json_abilities_to_vec(&grant.abilities.unwrap_or(token_abilities));
    let vault_record = (*grant.vault).clone();

    let ctx = VaultContext::from_record(&vault_record, abilities.clone(), vault_config).map_err(|err| {
        tracing::error!(vault_slug = %vault_record.slug, error = %err, "Failed to open vault filesystem");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "message": "Failed to open granted vault." })),
        )
            .into_response()
    })?;

    laravel::context::add_hidden(
        RESOLVED_VAULT_CONTEXT_KEY,
        ResolvedVaultInfo {
            id: vault_record.id,
            slug: vault_record.slug,
            name: vault_record.name,
            kind: vault_record.kind,
            abilities,
        },
    );

    Ok(ctx)
}

/// Per-vault rate limiter for `/api/v/{slug}/mcp` (120 req/min keyed by `mcp:{vault_id}`).
#[middleware]
pub async fn throttle_vault_mcp(request: Request, next: Next) -> laravel::Result<Response> {
    let bucket = match request.extension::<VaultContext>() {
        Some(ctx) => format!("mcp:{}", ctx.id()),
        None => "mcp".to_string(),
    };
    Throttle::per_minute(120).bucket(bucket).handle(request, next).await
}

/// Per-vault rate limiter for `/api/v/{slug}/daily-harvests` (60 req/min keyed by `harvest:{vault_id}`).
#[middleware]
pub async fn throttle_vault_harvest(request: Request, next: Next) -> laravel::Result<Response> {
    let bucket = match request.extension::<VaultContext>() {
        Some(ctx) => format!("harvest:{}", ctx.id()),
        None => "harvest".to_string(),
    };
    Throttle::per_minute(60).bucket(bucket).handle(request, next).await
}

/// Validate that a route `slug` matches `^[a-z0-9][a-z0-9-]{1,31}$`.
pub(crate) fn is_valid_slug_param(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    if !(2..=32).contains(&bytes.len()) {
        return false;
    }
    if !(bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit()) {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'-')
}

fn json_abilities_to_vec(value: &serde_json::Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(|v| v.as_str().map(ToOwned::to_owned)).collect())
        .unwrap_or_default()
}

fn ambiguous_vault_response() -> Response {
    (
        StatusCode::BAD_REQUEST,
        Json(json!({ "message": "Ambiguous vault for token; use /api/v/{slug}/..." })),
    )
        .into_response()
}
