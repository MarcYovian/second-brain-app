pub mod protocol;
pub mod tools;

use laravel::model::create;
use serde_json::{Value, json};

use crate::models::{ApiToken, McpAuditLog};
use crate::vault::VaultContext;
use protocol::{JsonRpcResponse, ParsedRpcMessage, RpcError, negotiate_protocol_version, parse_rpc_message};
use tools::{ToolContext, find_tool, list_schemas};

/// Dispatch a raw JSON-RPC 2.0 MCP request body within an authorized [`VaultContext`].
///
/// Returns `None` for notifications (which must respond with HTTP 202 and an empty body).
pub async fn dispatch(raw_body: &[u8], vault_ctx: VaultContext, api_token_id: Option<i64>) -> Option<JsonRpcResponse> {
    let parsed = match parse_rpc_message(raw_body) {
        Ok(msg) => msg,
        Err(boxed) => return Some(JsonRpcResponse::err(boxed.0, boxed.1)),
    };

    let (id, method, params) = match parsed {
        ParsedRpcMessage::Notification { .. } => return None,
        ParsedRpcMessage::Request { id, method, params } => (id, method, params),
    };

    let response = match method.as_str() {
        "initialize" => JsonRpcResponse::ok(
            id,
            json!({
                "protocolVersion": negotiate_protocol_version(&params),
                "capabilities": {
                    "tools": {
                        "listChanged": false
                    }
                },
                "serverInfo": {
                    "name": format!("second-brain:{}", vault_ctx.slug()),
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": format!(
                    "Vault: {} ({}). All paths are relative to this vault.",
                    vault_ctx.name(),
                    vault_ctx.kind()
                )
            }),
        ),
        "ping" => JsonRpcResponse::ok(id, json!({})),
        "tools/list" => JsonRpcResponse::ok(
            id,
            json!({
                "tools": list_schemas()
            }),
        ),
        "tools/call" => dispatch_tool_call(id, params, vault_ctx, api_token_id).await,
        other => JsonRpcResponse::err(id, RpcError::method_not_found(other)),
    };

    Some(response)
}

async fn dispatch_tool_call(
    id: Value,
    params: Value,
    vault_ctx: VaultContext,
    api_token_id: Option<i64>,
) -> JsonRpcResponse {
    let Some(obj) = params.as_object() else {
        return JsonRpcResponse::err(id, RpcError::invalid_params("tools/call params must be an object"));
    };

    let Some(name) = obj.get("name").and_then(Value::as_str) else {
        return JsonRpcResponse::err(id, RpcError::invalid_params("tools/call requires a string 'name'"));
    };

    let arguments = match obj.get("arguments") {
        None | Some(Value::Null) => Value::Object(Default::default()),
        Some(val @ Value::Object(_)) => val.clone(),
        Some(_) => {
            return JsonRpcResponse::err(id, RpcError::invalid_params("tools/call 'arguments' must be an object"));
        }
    };

    let vault_id = vault_ctx.id();
    let path_hash = extract_path_hash(&arguments);

    let Some(tool) = find_tool(name) else {
        record_audit_log(
            vault_id,
            api_token_id,
            name,
            path_hash.as_deref(),
            false,
            Some("-32602"),
        )
        .await;
        return JsonRpcResponse::err(id, RpcError::invalid_params(format!("Unknown tool: {name}")));
    };

    match (tool.call)(ToolContext { vault: vault_ctx }, arguments).await {
        Ok(call_result) => {
            let is_err = call_result.is_error;
            let error_code = if is_err { Some("tool_error") } else { None };
            match serde_json::to_value(call_result) {
                Ok(val) => {
                    record_audit_log(vault_id, api_token_id, name, path_hash.as_deref(), !is_err, error_code).await;
                    JsonRpcResponse::ok(id, val)
                }
                Err(err) => {
                    record_audit_log(
                        vault_id,
                        api_token_id,
                        name,
                        path_hash.as_deref(),
                        false,
                        Some("-32603"),
                    )
                    .await;
                    JsonRpcResponse::err(id, RpcError::internal_error(err.to_string()))
                }
            }
        }
        Err(rpc_err) => {
            let code_str = rpc_err.code.to_string();
            record_audit_log(
                vault_id,
                api_token_id,
                name,
                path_hash.as_deref(),
                false,
                Some(&code_str),
            )
            .await;
            JsonRpcResponse::err(id, rpc_err)
        }
    }
}

fn extract_path_hash(arguments: &Value) -> Option<String> {
    let obj = arguments.as_object()?;
    for key in ["file_path", "source_path", "dir_path"] {
        if let Some(raw) = obj.get(key).and_then(Value::as_str).map(str::trim)
            && !raw.is_empty()
        {
            return Some(ApiToken::hash_token(raw));
        }
    }
    None
}

async fn record_audit_log(
    vault_id: i64,
    api_token_id: Option<i64>,
    tool: &str,
    path_hash: Option<&str>,
    ok: bool,
    error_code: Option<&str>,
) {
    if let Err(err) = create!(McpAuditLog {
        vault_id,
        api_token_id,
        tool,
        path_hash,
        ok,
        error_code,
    })
    .await
    {
        tracing::warn!(vault_id, tool, error = %err, "Failed to write McpAuditLog");
    }
}
