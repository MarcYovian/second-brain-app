use laravel::axum::Extension;
use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::storage::Bytes;
use serde_json::json;

use crate::config::VaultConfig;
use crate::http::guards::current_api_token_id;
use crate::http::middleware::resolve_single_grant_or_400;
use crate::mcp;
use crate::vault::VaultContext;

/// Handle `POST /api/v/{slug}/mcp` stateless Streamable HTTP JSON-RPC 2.0 requests.
pub async fn store_vault(Extension(vault_ctx): Extension<VaultContext>, body: Bytes) -> Response {
    let token_id = current_api_token_id();
    match mcp::dispatch(&body, vault_ctx, token_id).await {
        Some(rpc_response) => Json(rpc_response).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// Handle legacy `POST /api/mcp` requests via single-grant vault resolution.
pub async fn store(vault_config: Section<VaultConfig>, body: Bytes) -> Response {
    let vault_ctx = match resolve_single_grant_or_400(&vault_config).await {
        Ok(ctx) => ctx,
        Err(resp) => return resp,
    };

    if !vault_ctx.has_ability("mcp") {
        return (
            StatusCode::FORBIDDEN,
            Json(json!({ "message": "Token lacks required ability: mcp" })),
        )
            .into_response();
    }

    let token_id = current_api_token_id();
    match mcp::dispatch(&body, vault_ctx, token_id).await {
        Some(rpc_response) => Json(rpc_response).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// Handle `GET /api/mcp` and `GET /api/v/{slug}/mcp` (SSE stream intentionally unsupported).
pub async fn show() -> Response {
    StatusCode::METHOD_NOT_ALLOWED
        .into_response()
        .with_header("allow", "POST")
}
