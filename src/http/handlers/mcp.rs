use laravel::config::Section;
use laravel::http::StatusCode;
use laravel::prelude::*;
use laravel::storage::Bytes;

use crate::config::VaultConfig;
use crate::mcp;

/// Handle `POST /api/mcp` stateless Streamable HTTP JSON-RPC 2.0 requests.
pub async fn store(vault_config: Section<VaultConfig>, body: Bytes) -> Response {
    match mcp::dispatch(&body, (*vault_config).clone()).await {
        Some(rpc_response) => Json(rpc_response).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

/// Handle `GET /api/mcp` (SSE stream intentionally unsupported in stateless mode).
pub async fn show() -> Response {
    StatusCode::METHOD_NOT_ALLOWED
        .into_response()
        .with_header("allow", "POST")
}
