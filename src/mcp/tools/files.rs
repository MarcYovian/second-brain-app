use serde::Serialize;
use serde_json::{Value, json};

use crate::mcp::protocol::{
    CallToolResult, RpcError, ensure_object_args, optional_bool, optional_str, require_str, require_string_array,
};
use crate::vault::{content_hash, frontmatter_to_json, parse_frontmatter};

use super::{ToolContext, ToolEntry, boxed};

#[derive(Serialize)]
struct BatchFileEntry {
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub fn tools() -> Vec<ToolEntry> {
    vec![
        ToolEntry {
            name: "list_files_in_vault",
            description: "List files in the vault, optionally recursively and filtered by extension.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "recursive": { "type": "boolean", "default": false, "description": "Whether to recurse into subdirectories." },
                        "extension": { "type": "string", "default": "", "description": "Optional file extension filter (e.g. md)." }
                    },
                    "required": []
                })
            },
            call: |ctx, args| boxed(list_files_in_vault(ctx, args)),
        },
        ToolEntry {
            name: "list_files_in_dir",
            description: "List immediate files and directories inside a vault directory.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "dir_path": { "type": "string", "default": "", "description": "Relative directory path inside the vault (empty for root)." }
                    },
                    "required": []
                })
            },
            call: |ctx, args| boxed(list_files_in_dir(ctx, args)),
        },
        ToolEntry {
            name: "get_file_contents",
            description: "Read the UTF-8 contents of a file in the vault, optionally including its SHA-256 content_hash.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_path": { "type": "string", "description": "Relative path of the file inside the vault." },
                        "include_hash": { "type": "boolean", "default": false, "description": "When true, return { path, content, content_hash } instead of plain text." }
                    },
                    "required": ["file_path"]
                })
            },
            call: |ctx, args| boxed(get_file_contents(ctx, args)),
        },
        ToolEntry {
            name: "batch_get_file_contents",
            description: "Read multiple files in the vault in a single request.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_paths": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "List of relative vault file paths to read."
                        }
                    },
                    "required": ["file_paths"]
                })
            },
            call: |ctx, args| boxed(batch_get_file_contents(ctx, args)),
        },
        ToolEntry {
            name: "get_frontmatter",
            description: "Parse and return YAML frontmatter as JSON for a markdown file.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_path": { "type": "string", "description": "Relative path of the markdown note inside the vault." }
                    },
                    "required": ["file_path"]
                })
            },
            call: |ctx, args| boxed(get_frontmatter(ctx, args)),
        },
    ]
}

async fn list_files_in_vault(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let recursive = optional_bool(&map, "recursive", false)?;
    let extension = optional_str(&map, "extension", "")?;
    let ext_filter = if extension.trim().is_empty() {
        None
    } else {
        Some(extension.trim())
    };

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    match vault.list_files(recursive, ext_filter) {
        Ok(paths) => {
            let strings: Vec<String> = paths.into_iter().map(|p| p.to_string()).collect();
            Ok(CallToolResult::from_serializable(&strings))
        }
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn list_files_in_dir(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let dir_path = optional_str(&map, "dir_path", "")?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    match vault.list_dir(&dir_path) {
        Ok(entries) => Ok(CallToolResult::from_serializable(&entries)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn get_file_contents(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_path = require_str(&map, "file_path")?;
    let include_hash = optional_bool(&map, "include_hash", false)?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let (vp, _) = match vault.resolve(&file_path) {
        Ok(resolved) => resolved,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    match vault.read_file(vp.as_str()) {
        Ok(content) => {
            if include_hash {
                let hash = content_hash(&content);
                Ok(CallToolResult::from_json(json!({
                    "path": vp.to_string(),
                    "content": content,
                    "content_hash": hash,
                })))
            } else {
                Ok(CallToolResult::from_json(Value::String(content)))
            }
        }
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn batch_get_file_contents(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_paths = require_string_array(&map, "file_paths")?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let entries: Vec<BatchFileEntry> = vault
        .batch_read(&file_paths)
        .into_iter()
        .map(|(path, res)| match res {
            Ok(content) => BatchFileEntry {
                path,
                content: Some(content),
                error: None,
            },
            Err(err) => BatchFileEntry {
                path,
                content: None,
                error: Some(err.to_string()),
            },
        })
        .collect();

    Ok(CallToolResult::from_serializable(&entries))
}

async fn get_frontmatter(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_path = require_str(&map, "file_path")?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let raw = match vault.read_file(&file_path) {
        Ok(content) => content,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let parsed = match parse_frontmatter(&raw) {
        Ok(parsed) => parsed,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    Ok(CallToolResult::from_json(json!({
        "file_path": file_path,
        "has_frontmatter": parsed.has_frontmatter,
        "frontmatter": frontmatter_to_json(&parsed.frontmatter),
    })))
}
