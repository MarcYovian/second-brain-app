use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::auth::Authenticated;
use laravel::config::Section;
use laravel::db::{self, col, values};
use laravel::http::StatusCode;
use laravel::inertia::{self, props};
use laravel::model::create;
use laravel::prelude::*;
use laravel::time::ToSpan;
use laravel::url;
use serde::Serialize;
use serde_json::{Value, json};

use crate::config::{OAuthConfig, VaultConfig};
use crate::http::middleware::is_valid_slug_param;
use crate::models::{
    ApiToken, ApiTokenVault, OAuthAuthCode, OAuthClient, OAuthRefreshToken, User, VaultRecord, is_valid_redirect_uri,
};
use crate::vault::{HostVaultMatch, resolve_host_vault};

const ALLOWED_SCOPE: &str = "mcp";

#[laravel::query]
#[derive(Debug, Clone, Default, Serialize)]
pub struct AuthorizeQuery {
    pub response_type: Option<String>,
    pub client_id: Option<String>,
    pub redirect_uri: Option<String>,
    pub scope: Option<String>,
    pub state: Option<String>,
    pub code_challenge: Option<String>,
    pub code_challenge_method: Option<String>,
    pub resource: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AuthorizeDecisionInput {
    pub client_id: String,
    pub redirect_uri: String,
    pub decision: String,
    pub scope: Option<String>,
    pub state: Option<String>,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub resource: Option<String>,
}

#[laravel::input]
pub struct TokenRequestInput {
    pub grant_type: Option<String>,
    pub code: Option<String>,
    pub redirect_uri: Option<String>,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
    pub code_verifier: Option<String>,
    pub refresh_token: Option<String>,
    pub resource: Option<String>,
}

#[laravel::input]
pub struct RegisterClientInput {
    pub client_name: Option<String>,
    pub redirect_uris: Option<Vec<String>>,
    pub token_endpoint_auth_method: Option<String>,
    pub scope: Option<String>,
}

#[derive(Serialize)]
struct OAuthVaultProp {
    slug: String,
    name: String,
    kind: String,
}

struct ResolvedOAuthTarget {
    canonical_resource: Option<String>,
    vault: VaultRecord,
}

async fn resolve_default_vault_for_oauth(owner_user_id: Option<u64>) -> laravel::Result<Option<VaultRecord>> {
    match owner_user_id {
        Some(uid) => {
            VaultRecord::query()
                .filter(VaultRecord::user_id.eq(uid) & VaultRecord::archived_at.is_null())
                .order_by(VaultRecord::is_default.desc())
                .order_by(VaultRecord::id.asc())
                .first()
                .await
        }
        None => VaultRecord::default_active().await,
    }
}

/// Validate `resource` (RFC 8707), scoped strictly to the matched vault subdomain when present.
async fn normalize_and_validate_resource(
    raw: Option<&str>,
    owner_user_id: Option<u64>,
    host_match: &HostVaultMatch,
) -> laravel::Result<Result<ResolvedOAuthTarget, &'static str>> {
    let app_root = url::to("/").trim_end_matches('/').to_string();
    let canonical_legacy_mcp = url::to("/api/mcp").trim_end_matches('/').to_string();

    if let HostVaultMatch::UnknownVaultHost = host_match {
        return Ok(Err("The requested resource indicator does not match this MCP server."));
    }

    if let HostVaultMatch::Matched(host_vault) = host_match {
        if let Some(uid) = owner_user_id
            && host_vault.user_id != uid
        {
            return Ok(Err("The requested resource indicator does not match this MCP server."));
        }

        let canonical_vault_mcp = format!("{app_root}/api/v/{}/mcp", host_vault.slug);
        let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
            return Ok(Ok(ResolvedOAuthTarget {
                canonical_resource: Some(canonical_legacy_mcp),
                vault: (**host_vault).clone(),
            }));
        };

        let candidate = trimmed.trim_end_matches('/');
        if candidate == canonical_legacy_mcp || candidate == app_root {
            return Ok(Ok(ResolvedOAuthTarget {
                canonical_resource: Some(canonical_legacy_mcp),
                vault: (**host_vault).clone(),
            }));
        }
        if candidate == canonical_vault_mcp {
            return Ok(Ok(ResolvedOAuthTarget {
                canonical_resource: Some(canonical_vault_mcp),
                vault: (**host_vault).clone(),
            }));
        }

        return Ok(Err("The requested resource indicator does not match this MCP server."));
    }

    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        let Some(vault) = resolve_default_vault_for_oauth(owner_user_id).await? else {
            return Ok(Err("No active vault is configured on this MCP server."));
        };
        return Ok(Ok(ResolvedOAuthTarget {
            canonical_resource: None,
            vault,
        }));
    };

    let candidate = trimmed.trim_end_matches('/');

    if candidate == canonical_legacy_mcp || candidate == app_root {
        let Some(vault) = resolve_default_vault_for_oauth(owner_user_id).await? else {
            return Ok(Err("No active vault is configured on this MCP server."));
        };
        return Ok(Ok(ResolvedOAuthTarget {
            canonical_resource: Some(canonical_legacy_mcp),
            vault,
        }));
    }

    let vault_prefix = format!("{app_root}/api/v/");
    if let Some(rest) = candidate.strip_prefix(&vault_prefix)
        && let Some(slug) = rest.strip_suffix("/mcp")
        && is_valid_slug_param(slug)
        && let Some(vault) = VaultRecord::find_by_slug(slug).await?
        && owner_user_id.is_none_or(|uid| vault.user_id == uid)
    {
        return Ok(Ok(ResolvedOAuthTarget {
            canonical_resource: Some(format!("{app_root}/api/v/{slug}/mcp")),
            vault,
        }));
    }

    Ok(Err("The requested resource indicator does not match this MCP server."))
}

/// Validate OAuth scope: empty defaults to `"mcp"`, or every whitespace-delimited token must equal `"mcp"`.
fn normalize_and_validate_scope(raw: Option<&str>) -> Result<String, &'static str> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(ALLOWED_SCOPE.to_string());
    };
    if trimmed.split_whitespace().all(|token| token == ALLOWED_SCOPE) {
        Ok(ALLOWED_SCOPE.to_string())
    } else {
        Err("Only the `mcp` scope is supported.")
    }
}

fn oauth_error_json(status: StatusCode, error: &str, description: &str) -> Response {
    (
        status,
        Json(json!({
            "error": error,
            "error_description": description,
        })),
    )
        .into_response()
        .with_header("cache-control", "no-store")
        .with_header("pragma", "no-cache")
}

fn oauth_token_success_json(access_token: String, expires_in: i64, refresh_token: String, scope: &str) -> Response {
    (
        StatusCode::OK,
        Json(json!({
            "access_token": access_token,
            "token_type": "Bearer",
            "expires_in": expires_in,
            "refresh_token": refresh_token,
            "scope": scope,
        })),
    )
        .into_response()
        .with_header("cache-control", "no-store")
        .with_header("pragma", "no-cache")
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn form_decode_component(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3])
                    && let Ok(val) = u8::from_str_radix(hex_str, 16)
                {
                    out.push(val);
                    i += 3;
                    continue;
                }
                out.push(b'%');
                i += 1;
            }
            other => {
                out.push(other);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn append_query_params(base_uri: &str, params: &[(&str, &str)]) -> String {
    let mut result = String::from(base_uri);
    let mut sep = if base_uri.contains('?') { '&' } else { '?' };
    for (k, v) in params {
        result.push(sep);
        result.push_str(&percent_encode(k));
        result.push('=');
        result.push_str(&percent_encode(v));
        sep = '&';
    }
    result
}

fn extract_basic_credentials(auth_header: &str) -> Option<(String, String)> {
    let encoded = auth_header
        .trim()
        .strip_prefix("Basic ")
        .or_else(|| auth_header.trim().strip_prefix("basic "))?
        .trim();
    let decoded_bytes = STANDARD.decode(encoded).ok()?;
    let decoded = String::from_utf8(decoded_bytes).ok()?;
    let (raw_id, raw_secret) = decoded.split_once(':')?;
    Some((form_decode_component(raw_id), form_decode_component(raw_secret)))
}

async fn validate_authorize_client_and_redirect(
    client_id: Option<&str>,
    redirect_uri: Option<&str>,
) -> Result<(OAuthClient, String), Response> {
    let Some(cid) = client_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Missing client_id.",
        ));
    };
    let Some(ruri) = redirect_uri.map(str::trim).filter(|s| !s.is_empty()) else {
        return Err(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Missing redirect_uri.",
        ));
    };

    let client = match OAuthClient::first_where(OAuthClient::client_id.eq(cid)).await {
        Ok(Some(c)) => c,
        Ok(None) => {
            return Err(oauth_error_json(
                StatusCode::BAD_REQUEST,
                "invalid_client",
                "Unknown OAuth client_id.",
            ));
        }
        Err(_) => {
            return Err(oauth_error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "Failed to lookup OAuth client.",
            ));
        }
    };

    if !client.has_redirect_uri(ruri) {
        return Err(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "redirect_uri is not registered for this client.",
        ));
    }

    Ok((client, ruri.to_string()))
}

fn redirect_response(request: &Request, target_url: &str) -> laravel::Result<Response> {
    if request.header("x-inertia").is_some() {
        let http_res = inertia::location(target_url)?;
        return Ok(http_res.into_response());
    }
    Ok(Redirect::to(target_url).into_response())
}

/// `GET /oauth/authorize`: Validate OAuth 2.1 request and render the consent page.
pub async fn authorize_show(
    Authenticated(user): Authenticated<User>,
    vault_config: Section<VaultConfig>,
    Query(query): Query<AuthorizeQuery>,
    request: Request,
) -> laravel::Result<Response> {
    let host_match = resolve_host_vault(&request.host(), &vault_config).await?;
    if matches!(host_match, HostVaultMatch::UnknownVaultHost) {
        return Err(laravel::abort(404));
    }

    // Never redirect on invalid client_id or unregistered redirect_uri (prevents open redirect).
    let (client, redirect_uri) =
        match validate_authorize_client_and_redirect(query.client_id.as_deref(), query.redirect_uri.as_deref()).await {
            Ok(pair) => pair,
            Err(err_resp) => return Ok(err_resp),
        };

    let state = query.state.as_deref().map(str::trim).filter(|s| !s.is_empty());

    let redirect_with_error = |err: &str, desc: &str| {
        let mut params = vec![("error", err), ("error_description", desc)];
        if let Some(st) = state {
            params.push(("state", st));
        }
        let target = append_query_params(&redirect_uri, &params);
        Ok(Redirect::to(&target).into_response())
    };

    if query.response_type.as_deref().map(str::trim) != Some("code") {
        return redirect_with_error("unsupported_response_type", "Only response_type=code is supported.");
    }

    let method = query
        .code_challenge_method
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    let challenge = query.code_challenge.as_deref().map(str::trim).unwrap_or_default();
    if method != "S256" || challenge.is_empty() {
        return redirect_with_error("invalid_request", "PKCE with code_challenge_method=S256 is required.");
    }

    let scope = match normalize_and_validate_scope(query.scope.as_deref()) {
        Ok(s) => s,
        Err(msg) => return redirect_with_error("invalid_scope", msg),
    };

    let target = match normalize_and_validate_resource(query.resource.as_deref(), Some(user.id), &host_match).await? {
        Ok(t) => t,
        Err(msg) => return redirect_with_error("invalid_target", msg),
    };

    let mcp_endpoint = target.canonical_resource.clone().unwrap_or_else(|| url::to("/api/mcp"));
    let vault_prop = OAuthVaultProp {
        slug: target.vault.slug,
        name: target.vault.name,
        kind: target.vault.kind,
    };

    Ok(inertia::render(
        "OAuth/Authorize",
        props! {
            client_name => client.name,
            client_id => client.client_id,
            redirect_uri => redirect_uri,
            scope => scope,
            state => state.map(ToOwned::to_owned),
            code_challenge => challenge.to_string(),
            code_challenge_method => method.to_string(),
            resource => target.canonical_resource.unwrap_or_else(|| mcp_endpoint.clone()),
            mcp_endpoint => mcp_endpoint,
            vault => vault_prop,
        },
    )
    .into_response())
}

/// `POST /oauth/authorize`: Handle user consent decision (`approve` or `deny`).
pub async fn authorize_store(
    Authenticated(user): Authenticated<User>,
    oauth_config: Section<OAuthConfig>,
    vault_config: Section<VaultConfig>,
    request: Request,
) -> laravel::Result<Response> {
    let host_match = resolve_host_vault(&request.host(), &vault_config).await?;
    if matches!(host_match, HostVaultMatch::UnknownVaultHost) {
        return Err(laravel::abort(404));
    }

    let input: AuthorizeDecisionInput = request.parse()?;

    let (client, redirect_uri) =
        match validate_authorize_client_and_redirect(Some(&input.client_id), Some(&input.redirect_uri)).await {
            Ok(pair) => pair,
            Err(err_resp) => return Ok(err_resp),
        };

    let state = input.state.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if input.decision.trim().eq_ignore_ascii_case("deny") {
        let mut params = vec![("error", "access_denied"), ("error_description", "User denied access.")];
        if let Some(st) = state {
            params.push(("state", st));
        }
        let target = append_query_params(&redirect_uri, &params);
        return redirect_response(&request, &target);
    }

    if !input.decision.trim().eq_ignore_ascii_case("approve") {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Decision must be `approve` or `deny`.",
        ));
    }

    if input.code_challenge_method.trim() != "S256" || input.code_challenge.trim().is_empty() {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "PKCE S256 challenge is required.",
        ));
    }

    let scope = match normalize_and_validate_scope(input.scope.as_deref()) {
        Ok(s) => s,
        Err(msg) => return Ok(oauth_error_json(StatusCode::BAD_REQUEST, "invalid_scope", msg)),
    };

    let target = match normalize_and_validate_resource(input.resource.as_deref(), Some(user.id), &host_match).await? {
        Ok(t) => t,
        Err(msg) => return Ok(oauth_error_json(StatusCode::BAD_REQUEST, "invalid_target", msg)),
    };

    let (plain_code, code_hash) = OAuthAuthCode::generate_code();
    let expires_at = laravel::now() + oauth_config.auth_code_ttl_secs.seconds();
    let vault_id = target.vault.id;

    create!(OAuthAuthCode {
        vault_id,
        oauth_client_id: client.id,
        user_id: user.id,
        code_hash: &code_hash,
        redirect_uri: &redirect_uri,
        scope: &scope,
        resource: target.canonical_resource.as_deref(),
        code_challenge: input.code_challenge.trim(),
        code_challenge_method: "S256",
        expires_at: expires_at.timestamp(),
    })
    .await?;

    let mut params = vec![("code", plain_code.as_str())];
    if let Some(st) = state {
        params.push(("state", st));
    }
    let target = append_query_params(&redirect_uri, &params);
    redirect_response(&request, &target)
}

async fn authenticate_token_client(request: &Request, input: &TokenRequestInput) -> Result<OAuthClient, Response> {
    let basic = request.header("authorization").and_then(extract_basic_credentials);

    let (client_id, client_secret) = match (basic, input.client_id.as_deref()) {
        (Some((bid, _)), Some(fid)) if bid != fid.trim() => {
            return Err(oauth_error_json(
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "Multiple differing client_id values supplied.",
            ));
        }
        (Some((bid, bsec)), _) => (bid, Some(bsec)),
        (None, Some(fid)) if !fid.trim().is_empty() => (
            fid.trim().to_string(),
            input.client_secret.as_deref().map(|s| s.to_string()),
        ),
        _ => {
            return Err(oauth_error_json(
                StatusCode::UNAUTHORIZED,
                "invalid_client",
                "Missing client credentials.",
            ));
        }
    };

    let client = match OAuthClient::first_where(OAuthClient::client_id.eq(client_id.as_str())).await {
        Ok(Some(c)) => c,
        Ok(None) => {
            return Err(oauth_error_json(
                StatusCode::UNAUTHORIZED,
                "invalid_client",
                "Unknown OAuth client.",
            ));
        }
        Err(_) => {
            return Err(oauth_error_json(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "Failed to lookup OAuth client.",
            ));
        }
    };

    if client.client_secret_hash.is_some() {
        let Some(secret) = client_secret.as_deref() else {
            return Err(oauth_error_json(
                StatusCode::UNAUTHORIZED,
                "invalid_client",
                "Client secret is required.",
            ));
        };
        if !client.verify_secret(secret) {
            return Err(oauth_error_json(
                StatusCode::UNAUTHORIZED,
                "invalid_client",
                "Invalid client credentials.",
            ));
        }
    }

    Ok(client)
}

async fn mint_oauth_token_pair(
    client: &OAuthClient,
    user_id: u64,
    vault_id: i64,
    scope: &str,
    resource: Option<&str>,
    oauth_config: &OAuthConfig,
) -> laravel::Result<(String, String)> {
    let now = laravel::now();
    let access_exp = (now.clone() + oauth_config.access_token_ttl_secs.seconds()).timestamp();
    let refresh_exp = (now.clone() + oauth_config.refresh_token_ttl_secs.seconds()).timestamp();

    let (plain_access, access_hash) = ApiToken::generate_token();
    let token_name = format!("OAuth: {}", client.name);
    let api_token = create!(ApiToken {
        user_id: user_id,
        name: &token_name,
        token_hash: &access_hash,
        abilities: json!([scope]),
        expires_at: Some(access_exp),
    })
    .await?;

    // Bind the minted token exclusively to the single authorized vault.
    ApiTokenVault::grant(api_token.id, vault_id, None).await?;

    let (plain_refresh, refresh_hash) = OAuthRefreshToken::generate_token();
    create!(OAuthRefreshToken {
        vault_id,
        oauth_client_id: client.id,
        user_id: user_id,
        api_token_id: api_token.id,
        token_hash: &refresh_hash,
        scope: scope,
        resource: resource,
        expires_at: refresh_exp,
    })
    .await?;

    let _ = db::table("oauth_clients")
        .filter(col("id").eq(client.id))
        .update(values! { last_used_at: now.timestamp() })
        .await;

    Ok((plain_access, plain_refresh))
}

/// `POST /oauth/token`: Exchange an authorization code (with PKCE S256) or refresh token for an access token.
pub async fn token(
    oauth_config: Section<OAuthConfig>,
    vault_config: Section<VaultConfig>,
    request: Request,
) -> laravel::Result<Response> {
    let host_match = resolve_host_vault(&request.host(), &vault_config).await?;
    if matches!(host_match, HostVaultMatch::UnknownVaultHost) {
        return Err(laravel::abort(404));
    }

    let Ok(input) = request.parse::<TokenRequestInput>() else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Malformed OAuth token request body.",
        ));
    };

    let client = match authenticate_token_client(&request, &input).await {
        Ok(c) => c,
        Err(resp) => return Ok(resp),
    };

    let grant_type = input.grant_type.as_deref().map(str::trim).unwrap_or_default();
    match grant_type {
        "authorization_code" => handle_authorization_code_grant(&client, &input, &oauth_config, &host_match).await,
        "refresh_token" => handle_refresh_token_grant(&client, &input, &oauth_config, &host_match).await,
        "" => Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Missing grant_type.",
        )),
        _ => Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "unsupported_grant_type",
            "Only authorization_code and refresh_token grants are supported.",
        )),
    }
}

async fn handle_authorization_code_grant(
    client: &OAuthClient,
    input: &TokenRequestInput,
    oauth_config: &OAuthConfig,
    host_match: &HostVaultMatch,
) -> laravel::Result<Response> {
    let Some(raw_code) = input.code.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Missing authorization code.",
        ));
    };
    let Some(redirect_uri) = input.redirect_uri.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Missing redirect_uri.",
        ));
    };
    let Some(code_verifier) = input.code_verifier.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Missing PKCE code_verifier.",
        ));
    };

    let requested_target = match normalize_and_validate_resource(input.resource.as_deref(), None, host_match).await? {
        Ok(t) => t,
        Err(msg) => return Ok(oauth_error_json(StatusCode::BAD_REQUEST, "invalid_target", msg)),
    };
    let requested_resource = requested_target.canonical_resource;

    let code_hash = ApiToken::hash_token(raw_code);
    let Some(auth_code) = OAuthAuthCode::first_where(OAuthAuthCode::code_hash.eq(code_hash)).await? else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Invalid authorization code.",
        ));
    };

    if auth_code.oauth_client_id != client.id
        || auth_code.redirect_uri != redirect_uri
        || auth_code.is_used()
        || auth_code.is_expired()
    {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Authorization code is expired, already used, or bound to another client/redirect.",
        ));
    }

    if let HostVaultMatch::Matched(host_vault) = host_match
        && auth_code.vault_id != host_vault.id
    {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "Authorization code cannot be redeemed on another vault host.",
        ));
    }

    if let (Some(bound), Some(req)) = (auth_code.resource.as_deref(), requested_resource.as_deref())
        && bound != req
    {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "Resource parameter does not match the authorized target.",
        ));
    }

    if requested_resource.is_some() && requested_target.vault.id != auth_code.vault_id {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "Resource parameter does not match the authorized vault.",
        ));
    }

    let Some(bound_vault) = VaultRecord::find(auth_code.vault_id).await? else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Authorized vault is no longer available.",
        ));
    };
    if bound_vault.archived_at.is_some() {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Authorized vault is archived.",
        ));
    }

    if !auth_code.verify_pkce_s256(code_verifier) {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "PKCE code_verifier verification failed.",
        ));
    }

    let now_ts = laravel::now().timestamp();
    let effective_resource = auth_code.resource.clone().or(requested_resource);
    let pair = db::transaction(async |_| {
        let updated = db::table("oauth_auth_codes")
            .filter(col("id").eq(auth_code.id) & col("used_at").is_null())
            .update(values! { used_at: now_ts, updated_at: now_ts })
            .await?;

        if updated != 1 {
            return Ok(None);
        }

        let (access, refresh) = mint_oauth_token_pair(
            client,
            auth_code.user_id,
            auth_code.vault_id,
            &auth_code.scope,
            effective_resource.as_deref(),
            oauth_config,
        )
        .await?;

        Ok(Some((access, refresh)))
    })
    .await?;

    let Some((access_token, refresh_token)) = pair else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Authorization code was already redeemed.",
        ));
    };

    Ok(oauth_token_success_json(
        access_token,
        oauth_config.access_token_ttl_secs,
        refresh_token,
        &auth_code.scope,
    ))
}

async fn handle_refresh_token_grant(
    client: &OAuthClient,
    input: &TokenRequestInput,
    oauth_config: &OAuthConfig,
    host_match: &HostVaultMatch,
) -> laravel::Result<Response> {
    let Some(raw_refresh) = input.refresh_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Missing refresh_token.",
        ));
    };

    let requested_target = match normalize_and_validate_resource(input.resource.as_deref(), None, host_match).await? {
        Ok(t) => t,
        Err(msg) => return Ok(oauth_error_json(StatusCode::BAD_REQUEST, "invalid_target", msg)),
    };
    let requested_resource = requested_target.canonical_resource;

    let token_hash = ApiToken::hash_token(raw_refresh);
    let Some(rt) = OAuthRefreshToken::first_where(OAuthRefreshToken::token_hash.eq(token_hash)).await? else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Invalid refresh token.",
        ));
    };

    if rt.oauth_client_id != client.id || rt.is_revoked() || rt.is_expired() {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Refresh token is revoked, expired, or does not belong to this client.",
        ));
    }

    if let HostVaultMatch::Matched(host_vault) = host_match
        && rt.vault_id != host_vault.id
    {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "Refresh token cannot be redeemed on another vault host.",
        ));
    }

    if let (Some(bound), Some(req)) = (rt.resource.as_deref(), requested_resource.as_deref())
        && bound != req
    {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "Resource parameter does not match the authorized target.",
        ));
    }

    if requested_resource.is_some() && requested_target.vault.id != rt.vault_id {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_target",
            "Refresh token cannot change the authorized vault.",
        ));
    }

    let Some(bound_vault) = VaultRecord::find(rt.vault_id).await? else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Authorized vault is no longer available.",
        ));
    };
    if bound_vault.archived_at.is_some() {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Authorized vault is archived.",
        ));
    }

    let now_ts = laravel::now().timestamp();
    let effective_resource = rt.resource.clone().or(requested_resource);
    let rotated = db::transaction(async |_| {
        let updated = db::table("oauth_refresh_tokens")
            .filter(col("id").eq(rt.id) & col("revoked_at").is_null())
            .update(values! { revoked_at: now_ts, updated_at: now_ts })
            .await?;

        if updated != 1 {
            return Ok(None);
        }

        ApiToken::query()
            .filter(ApiToken::id.eq(rt.api_token_id))
            .delete()
            .await?;

        let (access, refresh) = mint_oauth_token_pair(
            client,
            rt.user_id,
            rt.vault_id,
            &rt.scope,
            effective_resource.as_deref(),
            oauth_config,
        )
        .await?;

        Ok(Some((access, refresh)))
    })
    .await?;

    let Some((access_token, new_refresh_token)) = rotated else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_grant",
            "Refresh token has already been rotated.",
        ));
    };

    Ok(oauth_token_success_json(
        access_token,
        oauth_config.access_token_ttl_secs,
        new_refresh_token,
        &rt.scope,
    ))
}

/// `POST /oauth/register`: Optional RFC 7591 Dynamic Client Registration gated by `OAUTH_ALLOW_DCR`.
pub async fn register(
    oauth_config: Section<OAuthConfig>,
    vault_config: Section<VaultConfig>,
    request: Request,
) -> laravel::Result<Response> {
    if matches!(
        resolve_host_vault(&request.host(), &vault_config).await?,
        HostVaultMatch::UnknownVaultHost
    ) {
        return Err(laravel::abort(404));
    }

    if !oauth_config.allow_dcr {
        return Ok(oauth_error_json(
            StatusCode::FORBIDDEN,
            "access_denied",
            "Dynamic client registration is disabled on this server.",
        ));
    }

    let Ok(input) = request.parse::<RegisterClientInput>() else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "Invalid JSON registration payload.",
        ));
    };

    let Some(raw_uris) = input.redirect_uris.filter(|v| !v.is_empty()) else {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_redirect_uri",
            "redirect_uris must be a non-empty array.",
        ));
    };

    let mut clean_uris = Vec::with_capacity(raw_uris.len());
    for raw in raw_uris {
        let trimmed = raw.trim().to_string();
        if !is_valid_redirect_uri(&trimmed) {
            return Ok(oauth_error_json(
                StatusCode::BAD_REQUEST,
                "invalid_redirect_uri",
                "Each redirect_uri must be a valid https:// or localhost http:// URL.",
            ));
        }
        if !clean_uris.contains(&trimmed) {
            clean_uris.push(trimmed);
        }
    }

    let auth_method = input
        .token_endpoint_auth_method
        .as_deref()
        .map(str::trim)
        .unwrap_or("none");
    let confidential = match auth_method {
        "none" => false,
        "client_secret_basic" | "client_secret_post" => true,
        _ => {
            return Ok(oauth_error_json(
                StatusCode::BAD_REQUEST,
                "invalid_client_metadata",
                "Unsupported token_endpoint_auth_method.",
            ));
        }
    };

    if normalize_and_validate_scope(input.scope.as_deref()).is_err() {
        return Ok(oauth_error_json(
            StatusCode::BAD_REQUEST,
            "invalid_client_metadata",
            "Only the `mcp` scope is supported.",
        ));
    }

    let Some(owner) = User::query().order_by(User::id.asc()).first().await? else {
        return Ok(oauth_error_json(
            StatusCode::SERVICE_UNAVAILABLE,
            "server_error",
            "No owner user configured yet.",
        ));
    };

    let client_name = input
        .client_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Dynamic MCP Client")
        .chars()
        .take(120)
        .collect::<String>();

    let (client_id, secret_pair) = OAuthClient::generate_credentials(confidential);
    let (plain_secret, secret_hash) = match secret_pair {
        Some((p, h)) => (Some(p), Some(h)),
        None => (None, None),
    };

    create!(OAuthClient {
        user_id: owner.id,
        name: &client_name,
        client_id: &client_id,
        client_secret_hash: secret_hash.as_deref(),
        redirect_uris: json!(clean_uris),
        is_dynamic: true,
    })
    .await?;

    let mut body = serde_json::Map::new();
    body.insert("client_id".to_string(), json!(client_id));
    if let Some(secret) = plain_secret {
        body.insert("client_secret".to_string(), json!(secret));
    }
    body.insert("client_name".to_string(), json!(client_name));
    body.insert("redirect_uris".to_string(), json!(clean_uris));
    body.insert("token_endpoint_auth_method".to_string(), json!(auth_method));
    body.insert(
        "grant_types".to_string(),
        json!(["authorization_code", "refresh_token"]),
    );
    body.insert("response_types".to_string(), json!(["code"]));
    body.insert("scope".to_string(), json!(ALLOWED_SCOPE));

    Ok((StatusCode::CREATED, Json(Value::Object(body)))
        .into_response()
        .with_header("cache-control", "no-store")
        .with_header("pragma", "no-cache"))
}
