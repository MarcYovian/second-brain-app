use serde_json::{Value, json};

use crate::actions::capture_text;
use crate::mcp::protocol::{CallToolResult, RpcError, ensure_object_args, optional_string_array, require_str};

use super::{ToolContext, ToolEntry, boxed};

pub fn tools() -> Vec<ToolEntry> {
    vec![ToolEntry {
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
    }]
}

async fn capture_inbox_note(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let title = require_str(&map, "title")?;
    let text = require_str(&map, "text")?;
    let tags = optional_string_array(&map, "tags")?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    match capture_text(&vault, &title, &text, &tags).await {
        Ok(result) => Ok(CallToolResult::from_serializable(&result)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}
