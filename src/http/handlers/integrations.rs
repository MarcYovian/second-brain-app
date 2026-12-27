use laravel::auth::Authenticated;
use laravel::axum::Extension;
use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::time::Timestamp;
use laravel::url;
use serde::Serialize;

use crate::actions::audit_summary::{DEFAULT_AUDIT_WINDOW_DAYS, summarize as summarize_audit_logs};
use crate::config::{OAuthConfig, VaultConfig};
use crate::mcp::tools::list_schemas;
use crate::models::{OAuthClient, User, VaultRecord};
use crate::vault::{VaultContext, vault_subdomain_mcp_url};

#[derive(Serialize)]
struct IntegrationToolItem {
    name: &'static str,
    description: &'static str,
}

#[derive(Serialize)]
struct OAuthClientItem {
    id: i64,
    name: String,
    client_id: String,
    redirect_uris: Vec<String>,
    is_public: bool,
    is_dynamic: bool,
    last_used_at: Option<Timestamp>,
    created_at: Timestamp,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    Extension(ctx): Extension<VaultContext>,
    oauth_config: Section<OAuthConfig>,
    vault_config: Section<VaultConfig>,
) -> laravel::Result<Page> {
    let slug = ctx.slug();
    let app_url = url::to("/").trim_end_matches('/').to_string();
    let mcp_endpoint = url::to(&format!("/api/v/{slug}/mcp"));
    let subdomain_mcp_endpoint = VaultRecord::find(ctx.id())
        .await?
        .and_then(|record| vault_subdomain_mcp_url(&record, &vault_config, &app_url));
    let capture_endpoint = url::to(&format!("/api/v/{slug}/captures"));
    let web_clip_endpoint = url::to(&format!("/api/v/{slug}/web-clips"));
    let daily_harvest_endpoint = url::to(&format!("/api/v/{slug}/daily-harvests"));
    let telegram_webhook_endpoint = url::to("/api/v1/webhooks/telegram");
    let oauth_metadata_url = url::to(&format!("/.well-known/oauth-protected-resource/api/v/{slug}/mcp"));
    let oauth_allow_dcr = oauth_config.allow_dcr;

    let tools: Vec<IntegrationToolItem> = list_schemas()
        .into_iter()
        .map(|schema| IntegrationToolItem {
            name: schema.name,
            description: schema.description,
        })
        .collect();

    let client_rows = OAuthClient::query()
        .filter(OAuthClient::user_id.eq(user.id))
        .order_by(OAuthClient::created_at.desc())
        .order_by(OAuthClient::id.desc())
        .get()
        .await?;

    let oauth_clients: Vec<OAuthClientItem> = client_rows
        .into_iter()
        .map(|client| {
            let redirect_uris = client.redirect_uri_list();
            let is_public = client.client_secret_hash.is_none();
            OAuthClientItem {
                id: client.id,
                name: client.name,
                client_id: client.client_id,
                redirect_uris,
                is_public,
                is_dynamic: client.is_dynamic,
                last_used_at: client.last_used_at,
                created_at: client.created_at,
            }
        })
        .collect();

    let audit_summary = summarize_audit_logs(&ctx, DEFAULT_AUDIT_WINDOW_DAYS).await?;

    Ok(inertia::render(
        "Integrations/Index",
        props! {
            app_url,
            mcp_endpoint,
            subdomain_mcp_endpoint,
            capture_endpoint,
            web_clip_endpoint,
            daily_harvest_endpoint,
            telegram_webhook_endpoint,
            oauth_metadata_url,
            oauth_allow_dcr,
            oauth_clients,
            tools,
            audit_summary,
        },
    ))
}
