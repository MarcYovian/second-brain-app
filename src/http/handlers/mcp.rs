use laravel::axum::Extension;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::storage::Bytes;

use crate::http::guards::current_api_token_id;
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

/// Handle `POST /api/mcp` via host-based vault resolution or legacy single-grant fallback.
pub async fn store(Extension(vault_ctx): Extension<VaultContext>, body: Bytes) -> Response {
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
