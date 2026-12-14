use laravel::config::Section;
use laravel::prelude::*;
use laravel::url;
use serde_json::{Value, json};

use crate::config::OAuthConfig;
use crate::http::middleware::is_valid_slug_param;

fn protected_resource_document_for(resource_path: &str) -> Value {
    let app_url = url::to("/").trim_end_matches('/').to_string();
    let mcp_resource = url::to(resource_path);

    json!({
        "resource": mcp_resource,
        "authorization_servers": [app_url],
        "bearer_methods_supported": ["header"],
        "scopes_supported": ["mcp"],
    })
}

/// Serve RFC 9728 OAuth 2.0 Protected Resource Metadata at `/.well-known/oauth-protected-resource`.
pub async fn protected_resource() -> Json<Value> {
    Json(protected_resource_document_for("/api/mcp"))
}

/// Serve RFC 9728 path-specific metadata at `/.well-known/oauth-protected-resource/api/mcp`.
pub async fn protected_resource_mcp() -> Json<Value> {
    Json(protected_resource_document_for("/api/mcp"))
}

/// Serve RFC 9728 vault-specific metadata at `/.well-known/oauth-protected-resource/api/v/{slug}/mcp`.
pub async fn protected_resource_vault_mcp(Params(slug): Params<String>) -> laravel::Result<Json<Value>> {
    let clean = slug.trim();
    if !is_valid_slug_param(clean) {
        return Err(laravel::abort(404));
    }

    Ok(Json(protected_resource_document_for(&format!("/api/v/{clean}/mcp"))))
}

/// Serve RFC 8414 OAuth 2.0 Authorization Server Metadata at `/.well-known/oauth-authorization-server`.
pub async fn authorization_server(oauth_config: Section<OAuthConfig>) -> Json<Value> {
    let issuer = url::to("/").trim_end_matches('/').to_string();
    let mut doc = serde_json::Map::new();
    doc.insert("issuer".to_string(), json!(issuer));
    doc.insert("authorization_endpoint".to_string(), json!(url::to("/oauth/authorize")));
    doc.insert("token_endpoint".to_string(), json!(url::to("/oauth/token")));
    if oauth_config.allow_dcr {
        doc.insert("registration_endpoint".to_string(), json!(url::to("/oauth/register")));
    }
    doc.insert("response_types_supported".to_string(), json!(["code"]));
    doc.insert(
        "grant_types_supported".to_string(),
        json!(["authorization_code", "refresh_token"]),
    );
    doc.insert(
        "token_endpoint_auth_methods_supported".to_string(),
        json!(["client_secret_basic", "client_secret_post", "none"]),
    );
    doc.insert("code_challenge_methods_supported".to_string(), json!(["S256"]));
    doc.insert("scopes_supported".to_string(), json!(["mcp"]));

    Json(Value::Object(doc))
}
