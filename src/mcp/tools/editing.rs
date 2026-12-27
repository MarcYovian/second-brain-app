use serde_json::{Value, json};

use crate::events::{NoteDeleted, NoteWritten};
use crate::mcp::protocol::{
    CallToolResult, RpcError, ensure_object_args, optional_bool, optional_opt_str, optional_str, require_str,
};
use crate::vault::{PatchMode, content_hash, patch_markdown};

use super::{ToolContext, ToolEntry, boxed};

pub fn tools() -> Vec<ToolEntry> {
    vec![
        ToolEntry {
            name: "put_content",
            description: "Write or overwrite a file in the vault atomically and queue re-indexing.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_path": { "type": "string", "description": "Relative vault file path." },
                        "content": { "type": "string", "description": "Full UTF-8 file content to write." },
                        "overwrite": { "type": "boolean", "default": true, "description": "Whether to overwrite an existing file." },
                        "expected_hash": { "type": "string", "description": "Optional SHA-256 content_hash of the current file for optimistic concurrency protection." }
                    },
                    "required": ["file_path", "content"]
                })
            },
            call: |ctx, args| boxed(put_content(ctx, args)),
        },
        ToolEntry {
            name: "append_content",
            description: "Append content to a file in the vault (creating it if missing) and queue re-indexing.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_path": { "type": "string", "description": "Relative vault file path." },
                        "content": { "type": "string", "description": "Content to append." }
                    },
                    "required": ["file_path", "content"]
                })
            },
            call: |ctx, args| boxed(append_content(ctx, args)),
        },
        ToolEntry {
            name: "patch_content",
            description: "Patch a markdown file targeting a heading, block ref (^id), frontmatter::key, or literal text.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_path": { "type": "string", "description": "Relative vault file path." },
                        "target": { "type": "string", "description": "Target heading, breadcrumb (A::B), ^block-id, frontmatter::key, or literal string." },
                        "content": { "type": "string", "description": "Content to insert or replace." },
                        "mode": {
                            "type": "string",
                            "enum": [
                                "append_to_section",
                                "prepend_to_section",
                                "replace_section",
                                "insert_before",
                                "insert_after",
                                "replace"
                            ],
                            "default": "append_to_section",
                            "description": "Patch operation mode."
                        },
                        "expected_hash": { "type": "string", "description": "Optional SHA-256 content_hash of the current file for optimistic concurrency protection." }
                    },
                    "required": ["file_path", "target", "content"]
                })
            },
            call: |ctx, args| boxed(patch_content(ctx, args)),
        },
        ToolEntry {
            name: "delete_file",
            description: "Soft-delete a file into 04_archive/trash or permanently remove it.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_path": { "type": "string", "description": "Relative vault file path." },
                        "permanent": { "type": "boolean", "default": false, "description": "If true, permanently delete instead of moving to trash." }
                    },
                    "required": ["file_path"]
                })
            },
            call: |ctx, args| boxed(delete_file(ctx, args)),
        },
        ToolEntry {
            name: "move_file",
            description: "Move or rename a file within the vault and update the index.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "source_path": { "type": "string", "description": "Current relative path inside the vault." },
                        "target_path": { "type": "string", "description": "Destination relative path inside the vault." }
                    },
                    "required": ["source_path", "target_path"]
                })
            },
            call: |ctx, args| boxed(move_file(ctx, args)),
        },
        ToolEntry {
            name: "create_dir",
            description: "Create a directory (and any missing parents) inside the vault.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "dir_path": { "type": "string", "description": "Relative directory path inside the vault." }
                    },
                    "required": ["dir_path"]
                })
            },
            call: |ctx, args| boxed(create_dir(ctx, args)),
        },
    ]
}

async fn put_content(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_path = require_str(&map, "file_path")?;
    let content = require_str(&map, "content")?;
    let overwrite = optional_bool(&map, "overwrite", true)?;
    let expected_hash = optional_opt_str(&map, "expected_hash")?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    if let Some(ref expected) = expected_hash {
        let current = match vault.read_file(&file_path) {
            Ok(raw) => raw,
            Err(_) => {
                return Ok(CallToolResult::error(format!(
                    "conflict: expected_hash provided for missing file '{file_path}'"
                )));
            }
        };
        let actual = content_hash(&current);
        if !actual.eq_ignore_ascii_case(expected) {
            return Ok(CallToolResult::error(format!(
                "conflict: expected_hash mismatch for '{file_path}' (expected {expected}, actual {actual})"
            )));
        }
    }

    let vp = match vault.write_atomic(&file_path, &content, overwrite) {
        Ok(vp) => vp,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let new_hash = content_hash(&content);
    let path = vp.to_string();
    if let Err(err) = (NoteWritten {
        vault_id: ctx.vault.id(),
        path: path.clone(),
    })
    .dispatch()
    .await
    {
        return Ok(CallToolResult::error(format!("failed to dispatch NoteWritten: {err}")));
    }

    Ok(CallToolResult::from_json(json!({
        "path": path,
        "written": true,
        "content_hash": new_hash,
    })))
}

async fn append_content(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_path = require_str(&map, "file_path")?;
    let content = require_str(&map, "content")?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let vp = match vault.append(&file_path, &content) {
        Ok(vp) => vp,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let path = vp.to_string();
    if let Err(err) = (NoteWritten {
        vault_id: ctx.vault.id(),
        path: path.clone(),
    })
    .dispatch()
    .await
    {
        return Ok(CallToolResult::error(format!("failed to dispatch NoteWritten: {err}")));
    }

    Ok(CallToolResult::from_json(json!({
        "path": path,
        "appended": true,
    })))
}

async fn patch_content(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_path = require_str(&map, "file_path")?;
    let target = require_str(&map, "target")?;
    let content = require_str(&map, "content")?;
    let mode_str = optional_str(&map, "mode", "append_to_section")?;
    let expected_hash = optional_opt_str(&map, "expected_hash")?;

    let mode = match parse_patch_mode(&mode_str) {
        Ok(mode) => mode,
        Err(msg) => return Ok(CallToolResult::error(msg)),
    };

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let raw = match vault.read_file(&file_path) {
        Ok(raw) => raw,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    if let Some(ref expected) = expected_hash {
        let actual = content_hash(&raw);
        if !actual.eq_ignore_ascii_case(expected) {
            return Ok(CallToolResult::error(format!(
                "conflict: expected_hash mismatch for '{file_path}' (expected {expected}, actual {actual})"
            )));
        }
    }

    let patched = match patch_markdown(&raw, &target, &content, mode) {
        Ok(updated) => updated,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let vp = match vault.write_atomic(&file_path, &patched, true) {
        Ok(vp) => vp,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let new_hash = content_hash(&patched);
    let path = vp.to_string();
    if let Err(err) = (NoteWritten {
        vault_id: ctx.vault.id(),
        path: path.clone(),
    })
    .dispatch()
    .await
    {
        return Ok(CallToolResult::error(format!("failed to dispatch NoteWritten: {err}")));
    }

    Ok(CallToolResult::from_json(json!({
        "path": path,
        "patched": true,
        "mode": mode_str,
        "content_hash": new_hash,
    })))
}

async fn delete_file(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_path = require_str(&map, "file_path")?;
    let permanent = optional_bool(&map, "permanent", false)?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let (vp, _) = match vault.resolve(&file_path) {
        Ok(resolved) => resolved,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let trash_path = match vault.delete_file(&file_path, permanent) {
        Ok(trash) => trash.map(|t| t.to_string()),
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let path = vp.to_string();
    if let Err(err) = (NoteDeleted {
        vault_id: ctx.vault.id(),
        path: path.clone(),
    })
    .dispatch()
    .await
    {
        return Ok(CallToolResult::error(format!("failed to dispatch NoteDeleted: {err}")));
    }

    Ok(CallToolResult::from_json(json!({
        "path": path,
        "deleted": true,
        "permanent": permanent,
        "trash_path": trash_path,
    })))
}

async fn move_file(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let source_path = require_str(&map, "source_path")?;
    let target_path = require_str(&map, "target_path")?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let (src_vp, _) = match vault.resolve(&source_path) {
        Ok(resolved) => resolved,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let dst_vp = match vault.move_file(&source_path, &target_path) {
        Ok(vp) => vp,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let src = src_vp.to_string();
    let dst = dst_vp.to_string();

    if let Err(err) = (NoteDeleted {
        vault_id: ctx.vault.id(),
        path: src.clone(),
    })
    .dispatch()
    .await
    {
        return Ok(CallToolResult::error(format!("failed to dispatch NoteDeleted: {err}")));
    }
    if let Err(err) = (NoteWritten {
        vault_id: ctx.vault.id(),
        path: dst.clone(),
    })
    .dispatch()
    .await
    {
        return Ok(CallToolResult::error(format!("failed to dispatch NoteWritten: {err}")));
    }

    Ok(CallToolResult::from_json(json!({
        "source_path": src,
        "target_path": dst,
        "moved": true,
    })))
}

async fn create_dir(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let dir_path = require_str(&map, "dir_path")?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    match vault.create_dir(&dir_path) {
        Ok(vp) => Ok(CallToolResult::from_json(json!({
            "path": vp.to_string(),
            "created": true,
        }))),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

fn parse_patch_mode(raw: &str) -> Result<PatchMode, String> {
    match raw.trim() {
        "append_to_section" => Ok(PatchMode::AppendToSection),
        "prepend_to_section" => Ok(PatchMode::PrependToSection),
        "replace_section" => Ok(PatchMode::ReplaceSection),
        "insert_before" => Ok(PatchMode::InsertBefore),
        "insert_after" => Ok(PatchMode::InsertAfter),
        "replace" => Ok(PatchMode::Replace),
        other => Err(format!(
            "invalid patch mode '{other}': expected append_to_section, prepend_to_section, replace_section, insert_before, insert_after, or replace"
        )),
    }
}
