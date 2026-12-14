pub mod protocol;
pub mod tools;

use serde_json::{Value, json};

use crate::config::VaultConfig;
use crate::vault::VaultContext;
use protocol::{JsonRpcResponse, ParsedRpcMessage, RpcError, negotiate_protocol_version, parse_rpc_message};
use tools::{ToolContext, find_tool, list_schemas};

/// Dispatch a raw JSON-RPC 2.0 MCP request body.
///
/// Returns `None` for notifications (which must respond with HTTP 202 and an empty body).
pub async fn dispatch(raw_body: &[u8], vault_config: VaultConfig) -> Option<JsonRpcResponse> {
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
                    "name": "second-brain-app",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }),
        ),
        "ping" => JsonRpcResponse::ok(id, json!({})),
        "tools/list" => JsonRpcResponse::ok(
            id,
            json!({
                "tools": list_schemas()
            }),
        ),
        "tools/call" => dispatch_tool_call(id, params, vault_config).await,
        other => JsonRpcResponse::err(id, RpcError::method_not_found(other)),
    };

    Some(response)
}

async fn dispatch_tool_call(id: Value, params: Value, vault_config: VaultConfig) -> JsonRpcResponse {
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

    let Some(tool) = find_tool(name) else {
        return JsonRpcResponse::err(id, RpcError::invalid_params(format!("Unknown tool: {name}")));
    };

    let vault = match VaultContext::resolve_default_legacy(&vault_config).await {
        Ok(ctx) => ctx,
        Err(err) => return JsonRpcResponse::err(id, RpcError::internal_error(err.to_string())),
    };

    match (tool.call)(ToolContext { vault }, arguments).await {
        Ok(call_result) => match serde_json::to_value(call_result) {
            Ok(val) => JsonRpcResponse::ok(id, val),
            Err(err) => JsonRpcResponse::err(id, RpcError::internal_error(err.to_string())),
        },
        Err(rpc_err) => JsonRpcResponse::err(id, rpc_err),
    }
}
