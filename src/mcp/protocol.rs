use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
pub const DEFAULT_PROTOCOL_VERSION: &str = "2025-03-26";

pub const JSONRPC_PARSE_ERROR: i64 = -32700;
pub const JSONRPC_INVALID_REQUEST: i64 = -32600;
pub const JSONRPC_METHOD_NOT_FOUND: i64 = -32601;
pub const JSONRPC_INVALID_PARAMS: i64 = -32602;
pub const JSONRPC_INTERNAL_ERROR: i64 = -32603;

#[derive(Debug, Clone)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    pub data: Option<Value>,
}

impl RpcError {
    pub fn parse_error(msg: impl Into<String>) -> Self {
        Self {
            code: JSONRPC_PARSE_ERROR,
            message: msg.into(),
            data: None,
        }
    }

    pub fn invalid_request(msg: impl Into<String>) -> Self {
        Self {
            code: JSONRPC_INVALID_REQUEST,
            message: msg.into(),
            data: None,
        }
    }

    pub fn method_not_found(method: &str) -> Self {
        Self {
            code: JSONRPC_METHOD_NOT_FOUND,
            message: format!("Method not found: {method}"),
            data: None,
        }
    }

    pub fn invalid_params(msg: impl Into<String>) -> Self {
        Self {
            code: JSONRPC_INVALID_PARAMS,
            message: msg.into(),
            data: None,
        }
    }

    pub fn internal_error(msg: impl Into<String>) -> Self {
        Self {
            code: JSONRPC_INTERNAL_ERROR,
            message: msg.into(),
            data: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcErrorBody {
    pub code: i64,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: &'static str,
    pub id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcErrorBody>,
}

impl JsonRpcResponse {
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Value, err: RpcError) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcErrorBody {
                code: err.code,
                message: err.message,
                data: err.data,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextContent {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CallToolResult {
    pub content: Vec<TextContent>,
    pub is_error: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub structured_content: Option<Value>,
}

impl CallToolResult {
    pub fn from_json(value: Value) -> Self {
        let text = match &value {
            Value::String(s) => s.clone(),
            other => serde_json::to_string_pretty(other).unwrap_or_else(|_| other.to_string()),
        };

        Self {
            content: vec![TextContent { kind: "text", text }],
            is_error: false,
            structured_content: Some(json!({ "result": value })),
        }
    }

    pub fn from_serializable(value: &impl Serialize) -> Self {
        match serde_json::to_value(value) {
            Ok(json_val) => Self::from_json(json_val),
            Err(err) => Self::error(format!("serialization error: {err}")),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            content: vec![TextContent {
                kind: "text",
                text: message.into(),
            }],
            is_error: true,
            structured_content: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSchema {
    pub name: &'static str,
    pub description: &'static str,
    pub input_schema: Value,
}

pub enum ParsedRpcMessage {
    Notification { method: String },
    Request { id: Value, method: String, params: Value },
}

/// Parse raw JSON-RPC 2.0 message bytes into a notification (no `id` key) or request.
pub fn parse_rpc_message(raw: &[u8]) -> Result<ParsedRpcMessage, Box<(Value, RpcError)>> {
    let val: Value = serde_json::from_slice(raw)
        .map_err(|err| Box::new((Value::Null, RpcError::parse_error(format!("Parse error: {err}")))))?;

    let Some(obj) = val.as_object() else {
        return Err(Box::new((
            Value::Null,
            RpcError::invalid_request("JSON-RPC payload must be an object"),
        )));
    };

    let has_id = obj.contains_key("id");
    let id = obj.get("id").cloned().unwrap_or(Value::Null);

    let jsonrpc = obj.get("jsonrpc").and_then(Value::as_str);
    if jsonrpc != Some("2.0") {
        return Err(Box::new((
            id,
            RpcError::invalid_request("jsonrpc version must be \"2.0\""),
        )));
    }

    let Some(method) = obj.get("method").and_then(Value::as_str) else {
        return Err(Box::new((id, RpcError::invalid_request("method must be a string"))));
    };

    if !has_id {
        return Ok(ParsedRpcMessage::Notification {
            method: method.to_string(),
        });
    }

    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    Ok(ParsedRpcMessage::Request {
        id,
        method: method.to_string(),
        params,
    })
}

pub fn negotiate_protocol_version(params: &Value) -> &'static str {
    let client_version = params
        .as_object()
        .and_then(|obj| obj.get("protocolVersion"))
        .and_then(Value::as_str);

    if let Some(requested) = client_version
        && let Some(&matched) = SUPPORTED_PROTOCOL_VERSIONS.iter().find(|&&v| v == requested)
    {
        return matched;
    }

    DEFAULT_PROTOCOL_VERSION
}

pub fn ensure_object_args(args: Value) -> Result<Map<String, Value>, RpcError> {
    match args {
        Value::Null => Ok(Map::new()),
        Value::Object(map) => Ok(map),
        _ => Err(RpcError::invalid_params("arguments must be a JSON object")),
    }
}

pub fn require_str(args: &Map<String, Value>, key: &str) -> Result<String, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Err(RpcError::invalid_params(format!("missing required parameter '{key}'"))),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(RpcError::invalid_params(format!("parameter '{key}' must be a string"))),
    }
}

pub fn optional_str(args: &Map<String, Value>, key: &str, default: &str) -> Result<String, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default.to_string()),
        Some(Value::String(s)) => Ok(s.clone()),
        Some(_) => Err(RpcError::invalid_params(format!("parameter '{key}' must be a string"))),
    }
}

pub fn optional_bool(args: &Map<String, Value>, key: &str, default: bool) -> Result<bool, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(RpcError::invalid_params(format!("parameter '{key}' must be a boolean"))),
    }
}

pub fn optional_usize(args: &Map<String, Value>, key: &str, default: usize) -> Result<usize, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => {
            if let Some(u) = n.as_u64() {
                usize::try_from(u).map_err(|_| RpcError::invalid_params(format!("parameter '{key}' is out of range")))
            } else {
                Err(RpcError::invalid_params(format!(
                    "parameter '{key}' must be a non-negative integer"
                )))
            }
        }
        Some(_) => Err(RpcError::invalid_params(format!(
            "parameter '{key}' must be an integer"
        ))),
    }
}

pub fn optional_i64(args: &Map<String, Value>, key: &str, default: i64) -> Result<i64, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => n
            .as_i64()
            .ok_or_else(|| RpcError::invalid_params(format!("parameter '{key}' must be an integer"))),
        Some(_) => Err(RpcError::invalid_params(format!(
            "parameter '{key}' must be an integer"
        ))),
    }
}

pub fn optional_f64(args: &Map<String, Value>, key: &str, default: f64) -> Result<f64, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => n
            .as_f64()
            .ok_or_else(|| RpcError::invalid_params(format!("parameter '{key}' must be a number"))),
        Some(_) => Err(RpcError::invalid_params(format!("parameter '{key}' must be a number"))),
    }
}

pub fn require_string_array(args: &Map<String, Value>, key: &str) -> Result<Vec<String>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Err(RpcError::invalid_params(format!("missing required parameter '{key}'"))),
        Some(Value::Array(items)) => parse_string_vec(items, key),
        Some(_) => Err(RpcError::invalid_params(format!(
            "parameter '{key}' must be an array of strings"
        ))),
    }
}

pub fn optional_string_array(args: &Map<String, Value>, key: &str) -> Result<Vec<String>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => parse_string_vec(items, key),
        Some(_) => Err(RpcError::invalid_params(format!(
            "parameter '{key}' must be an array of strings"
        ))),
    }
}

pub fn optional_opt_str(args: &Map<String, Value>, key: &str) -> Result<Option<String>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                Ok(Some(trimmed.to_string()))
            }
        }
        Some(_) => Err(RpcError::invalid_params(format!("parameter '{key}' must be a string"))),
    }
}

pub fn optional_opt_i64(args: &Map<String, Value>, key: &str) -> Result<Option<i64>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_i64()
            .map(Some)
            .ok_or_else(|| RpcError::invalid_params(format!("parameter '{key}' must be an integer"))),
        Some(_) => Err(RpcError::invalid_params(format!(
            "parameter '{key}' must be an integer"
        ))),
    }
}

pub fn optional_opt_string_array(args: &Map<String, Value>, key: &str) -> Result<Option<Vec<String>>, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Array(items)) => parse_string_vec(items, key).map(Some),
        Some(_) => Err(RpcError::invalid_params(format!(
            "parameter '{key}' must be an array of strings"
        ))),
    }
}

pub fn require_object(args: &Map<String, Value>, key: &str) -> Result<Value, RpcError> {
    match args.get(key) {
        None | Some(Value::Null) => Err(RpcError::invalid_params(format!("missing required parameter '{key}'"))),
        Some(val @ Value::Object(_)) => Ok(val.clone()),
        Some(_) => Err(RpcError::invalid_params(format!("parameter '{key}' must be an object"))),
    }
}

fn parse_string_vec(items: &[Value], key: &str) -> Result<Vec<String>, RpcError> {
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(s) = item.as_str() else {
            return Err(RpcError::invalid_params(format!(
                "parameter '{key}' must contain only strings"
            )));
        };
        out.push(s.to_string());
    }
    Ok(out)
}
