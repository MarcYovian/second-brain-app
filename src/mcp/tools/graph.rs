use serde::Serialize;
use serde_json::{Value, json};

use crate::mcp::protocol::{CallToolResult, RpcError, ensure_object_args, require_str};
use crate::models::{Note, NoteLink};
use crate::vault::{VaultPath, scope};

use super::{ToolContext, ToolEntry, boxed};

#[derive(Serialize)]
struct BacklinkItem {
    source_path: String,
    source_title: String,
    target_path: String,
    line: i32,
    context: String,
}

#[derive(Serialize)]
struct OutlinkItem {
    target_path: String,
    resolved_path: Option<String>,
    resolved_title: Option<String>,
    line: i32,
    context: String,
}

pub fn tools() -> Vec<ToolEntry> {
    vec![
        ToolEntry {
            name: "get_backlinks",
            description: "List incoming links pointing to a vault note from the indexed note graph.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_path": { "type": "string", "description": "Relative path of the target note." }
                    },
                    "required": ["file_path"]
                })
            },
            call: |ctx, args| boxed(get_backlinks(ctx, args)),
        },
        ToolEntry {
            name: "get_outlinks",
            description: "List outgoing wikilinks and markdown links from a vault note.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "file_path": { "type": "string", "description": "Relative path of the source note." }
                    },
                    "required": ["file_path"]
                })
            },
            call: |ctx, args| boxed(get_outlinks(ctx, args)),
        },
    ]
}

async fn get_backlinks(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_path = require_str(&map, "file_path")?;

    let vp = match resolve_note_path(&ctx, &file_path) {
        Ok(vp) => vp,
        Err(err_result) => return Ok(err_result),
    };

    let note = match scope::notes(&ctx.vault)
        .filter(Note::path.eq(vp.as_str()))
        .first()
        .await
    {
        Ok(Some(note)) => note,
        Ok(None) => return check_disk_fallback(&ctx, &vp, Vec::<BacklinkItem>::new()),
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let links = match scope::links(&ctx.vault)
        .with(NoteLink::source_note)
        .filter(NoteLink::target_note_id.eq(Some(note.id)))
        .order_by(NoteLink::id.asc())
        .get()
        .await
    {
        Ok(links) => links,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let items: Vec<BacklinkItem> = links
        .into_iter()
        .map(|link| BacklinkItem {
            source_path: link.source_note.path.clone(),
            source_title: link.source_note.title.clone(),
            target_path: link.target_path,
            line: link.line,
            context: link.context,
        })
        .collect();

    Ok(CallToolResult::from_serializable(&items))
}

async fn get_outlinks(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let file_path = require_str(&map, "file_path")?;

    let vp = match resolve_note_path(&ctx, &file_path) {
        Ok(vp) => vp,
        Err(err_result) => return Ok(err_result),
    };

    let note = match scope::notes(&ctx.vault)
        .filter(Note::path.eq(vp.as_str()))
        .first()
        .await
    {
        Ok(Some(note)) => note,
        Ok(None) => return check_disk_fallback(&ctx, &vp, Vec::<OutlinkItem>::new()),
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let links = match scope::links(&ctx.vault)
        .with(NoteLink::target_note)
        .filter(NoteLink::source_note_id.eq(note.id))
        .order_by(NoteLink::line.asc())
        .get()
        .await
    {
        Ok(links) => links,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let items: Vec<OutlinkItem> = links
        .into_iter()
        .map(|link| {
            let (resolved_path, resolved_title) = match link.target_note.as_ref() {
                Some(target) => (Some(target.path.clone()), Some(target.title.clone())),
                None => (None, None),
            };
            OutlinkItem {
                target_path: link.target_path,
                resolved_path,
                resolved_title,
                line: link.line,
                context: link.context,
            }
        })
        .collect();

    Ok(CallToolResult::from_serializable(&items))
}

fn resolve_note_path(ctx: &ToolContext, raw: &str) -> Result<VaultPath, CallToolResult> {
    let vault = ctx.open_vault().map_err(|err| CallToolResult::error(err.to_string()))?;
    let (vp, _) = vault
        .resolve(raw)
        .map_err(|err| CallToolResult::error(err.to_string()))?;
    Ok(vp)
}

fn check_disk_fallback<T: Serialize>(
    ctx: &ToolContext,
    vp: &VaultPath,
    empty: Vec<T>,
) -> Result<CallToolResult, RpcError> {
    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    match vault.resolve(vp.as_str()) {
        Ok((_, abs)) if abs.exists() => Ok(CallToolResult::from_serializable(&empty)),
        Ok(_) => Ok(CallToolResult::error(format!("note not found: {vp}"))),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}
