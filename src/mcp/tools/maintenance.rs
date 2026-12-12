use serde_json::{Value, json};

use crate::jobs::RebuildIndex;
use crate::mcp::protocol::{CallToolResult, RpcError, ensure_object_args, optional_bool};
use crate::vault::{GitIdentity, git_sync, index_full_vault};

use super::{ToolContext, ToolEntry, boxed};

pub fn tools() -> Vec<ToolEntry> {
    vec![
        ToolEntry {
            name: "git_sync",
            description: "Synchronize the vault git repository (status, fetch, pull --rebase, commit, push).",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {},
                    "required": []
                })
            },
            call: |ctx, args| boxed(tool_git_sync(ctx, args)),
        },
        ToolEntry {
            name: "rebuild_search_index",
            description: "Rebuild or synchronize the full vault search and graph index in PostgreSQL.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "force": { "type": "boolean", "default": false, "description": "Re-index notes even if content hash matches." },
                        "background": { "type": "boolean", "default": true, "description": "Dispatch RebuildIndex job asynchronously if true, or run inline if false." }
                    },
                    "required": []
                })
            },
            call: |ctx, args| boxed(tool_rebuild_search_index(ctx, args)),
        },
    ]
}

async fn tool_git_sync(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let _ = ensure_object_args(args)?;

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let identity = GitIdentity {
        author_name: ctx.vault_config.git_author_name.clone(),
        author_email: ctx.vault_config.git_author_email.clone(),
        committer_name: ctx.vault_config.git_committer_name.clone(),
        committer_email: ctx.vault_config.git_committer_email.clone(),
    };

    match git_sync(&vault, &identity).await {
        Ok(result) => Ok(CallToolResult::from_serializable(&result)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn tool_rebuild_search_index(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let force = optional_bool(&map, "force", false)?;
    let background = optional_bool(&map, "background", true)?;

    if background {
        if let Err(err) = (RebuildIndex { force }).dispatch().await {
            return Ok(CallToolResult::error(format!("failed to dispatch RebuildIndex: {err}")));
        }

        return Ok(CallToolResult::from_json(json!({
            "queued": true,
            "force": force,
            "background": true,
        })));
    }

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    match index_full_vault(&vault, force).await {
        Ok(summary) => Ok(CallToolResult::from_json(json!({
            "queued": false,
            "force": force,
            "background": false,
            "summary": summary,
        }))),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}
