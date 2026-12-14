use laravel::auth::Authenticated;
use laravel::http::HeaderMap;
use laravel::inertia;
use laravel::model::create;
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::http::handlers::vaults::redirect_to_default_vault_path;
use crate::models::{ApiToken, OAuthClient, OAuthRefreshToken, User, is_valid_redirect_uri};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreOAuthClientInput {
    #[validate(required, max_length(255))]
    pub name: String,
    #[validate(required)]
    pub redirect_uris: String,
    #[serde(default)]
    pub is_public: bool,
}

fn parse_redirect_uris(raw: &str) -> Result<Vec<String>, &'static str> {
    let mut parsed = Vec::new();
    for line in raw.lines().flat_map(|l| l.split(',')) {
        let candidate = line.trim();
        if candidate.is_empty() {
            continue;
        }
        if !is_valid_redirect_uri(candidate) {
            return Err(
                "Each redirect URI must start with https:// or http://localhost / http://127.0.0.1 without fragments.",
            );
        }
        if !parsed.iter().any(|existing| existing == candidate) {
            parsed.push(candidate.to_string());
        }
    }

    if parsed.is_empty() {
        return Err("Provide at least one valid redirect URI.");
    }

    Ok(parsed)
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    headers: HeaderMap,
    Valid(input): Valid<StoreOAuthClientInput>,
) -> laravel::Result<Redirect> {
    let clean_name = input.name.trim();
    if clean_name.is_empty() {
        invalid!(name => "The name field is required.");
    }

    let uris = match parse_redirect_uris(&input.redirect_uris) {
        Ok(list) => list,
        Err(msg) => invalid!(redirect_uris => msg),
    };

    let confidential = !input.is_public;
    let (client_id, secret_pair) = OAuthClient::generate_credentials(confidential);
    let (plain_secret, secret_hash) = match secret_pair {
        Some((p, h)) => (Some(p), Some(h)),
        None => (None, None),
    };

    create!(OAuthClient {
        user_id: user.id,
        name: clean_name,
        client_id: &client_id,
        client_secret_hash: secret_hash.as_deref(),
        redirect_uris: json!(uris),
        is_dynamic: false,
    })
    .await?;

    inertia::flash(
        "created_oauth_client",
        json!({
            "name": clean_name,
            "client_id": client_id,
            "client_secret": plain_secret,
        }),
    )?;
    inertia::flash(
        "toast",
        "OAuth MCP client created. Copy the client secret now; it will not be shown again.",
    )?;

    redirect_to_integrations(&user, &headers).await
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    headers: HeaderMap,
    oauth_client: OAuthClient,
) -> laravel::Result<Redirect> {
    if oauth_client.user_id != user.id {
        return Err(laravel::abort(403));
    }

    let refresh_rows = OAuthRefreshToken::query()
        .filter(OAuthRefreshToken::oauth_client_id.eq(oauth_client.id))
        .get()
        .await?;

    let api_token_ids: Vec<i64> = refresh_rows.into_iter().map(|r| r.api_token_id).collect();
    if !api_token_ids.is_empty() {
        ApiToken::query()
            .filter(ApiToken::id.is_in(api_token_ids))
            .delete()
            .await?;
    }

    OAuthClient::query()
        .filter(OAuthClient::id.eq(oauth_client.id))
        .delete()
        .await?;

    inertia::flash("toast", "OAuth MCP client revoked.")?;
    redirect_to_integrations(&user, &headers).await
}

async fn redirect_to_integrations(user: &User, headers: &HeaderMap) -> laravel::Result<Redirect> {
    if let Some(referer) = headers.get("referer").and_then(|v| v.to_str().ok())
        && let Some(idx) = referer.find("/v/")
    {
        let tail = &referer[idx..];
        let path = tail.split('?').next().unwrap_or(tail);
        if path.ends_with("/integrations") {
            return Ok(Redirect::to(path));
        }
    }

    redirect_to_default_vault_path(user, "/integrations").await
}
