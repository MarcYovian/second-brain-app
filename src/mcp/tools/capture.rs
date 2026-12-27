use std::str::FromStr;

use serde_json::{Value, json};

use crate::actions::capture_text;
use crate::actions::session_notes::{SessionNoteInput, SessionNoteKind, save_session_note};
use crate::mcp::protocol::{
    CallToolResult, RpcError, ensure_object_args, optional_opt_str, optional_str, optional_string_array, require_str,
};

use super::{ToolContext, ToolEntry, boxed};

pub fn tools() -> Vec<ToolEntry> {
    vec![
        ToolEntry {
            name: "capture_inbox_note",
            description: "Capture a quick note into 00_raw/inbox/ with frontmatter and trigger indexing.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "title": { "type": "string", "description": "Note title." },
                        "text": { "type": "string", "description": "Markdown body text." },
                        "tags": {
                            "type": "array",
                            "items": { "type": "string" },
                            "default": [],
                            "description": "Optional list of tags."
                        }
                    },
                    "required": ["title", "text"]
                })
            },
            call: |ctx, args| boxed(capture_inbox_note(ctx, args)),
        },
        ToolEntry {
            name: "save_session_note",
            description: "Save a structured session handoff or negative-knowledge lesson outside 02_wiki/ with auto_synthesize: false.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": ["handoff", "lesson"], "description": "Type of episodic session note." },
                        "title": { "type": "string", "description": "Short descriptive title." },
                        "problem": { "type": "string", "description": "Problem statement or task context." },
                        "failed_attempts": {
                            "type": "array",
                            "items": { "type": "string" },
                            "default": [],
                            "description": "Negative knowledge: approaches tried that failed and why."
                        },
                        "resolution": { "type": "string", "description": "Resolution reached or concrete next steps." },
                        "project_slug": { "type": "string", "description": "Optional project slug (saves under 01_projects/<slug>/handoffs/; otherwise 00_raw/handoffs/)." },
                        "related_files": {
                            "type": "array",
                            "items": { "type": "string" },
                            "default": [],
                            "description": "Optional list of related repo or vault file paths."
                        },
                        "tags": {
                            "type": "array",
                            "items": { "type": "string" },
                            "default": [],
                            "description": "Optional tags."
                        },
                        "status": {
                            "type": "string",
                            "enum": ["active", "resolved", "superseded"],
                            "default": "active",
                            "description": "Lifecycle status of the session note."
                        },
                        "expires_at": { "type": "string", "description": "Optional expiration date in YYYY-MM-DD format." }
                    },
                    "required": ["kind", "title", "problem", "resolution"]
                })
            },
            call: |ctx, args| boxed(tool_save_session_note(ctx, args)),
        },
    ]
}

async fn capture_inbox_note(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let title = require_str(&map, "title")?;
    let text = require_str(&map, "text")?;
    let tags = optional_string_array(&map, "tags")?;

    match capture_text(&ctx.vault, &title, &text, &tags).await {
        Ok(result) => Ok(CallToolResult::from_serializable(&result)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn tool_save_session_note(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let kind_raw = require_str(&map, "kind")?;
    let kind = match SessionNoteKind::from_str(&kind_raw) {
        Ok(kind) => kind,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let input = SessionNoteInput {
        kind,
        title: require_str(&map, "title")?,
        problem: require_str(&map, "problem")?,
        failed_attempts: optional_string_array(&map, "failed_attempts")?,
        resolution: require_str(&map, "resolution")?,
        project_slug: optional_opt_str(&map, "project_slug")?,
        related_files: optional_string_array(&map, "related_files")?,
        tags: optional_string_array(&map, "tags")?,
        status: optional_str(&map, "status", "active")?,
        expires_at: optional_opt_str(&map, "expires_at")?,
    };

    match save_session_note(&ctx.vault, input).await {
        Ok(result) => Ok(CallToolResult::from_serializable(&result)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}
