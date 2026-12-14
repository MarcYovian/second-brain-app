use serde_json::{Value, json};

use crate::mcp::protocol::{
    CallToolResult, RpcError, ensure_object_args, optional_bool, optional_f64, optional_usize, require_object,
    require_str,
};
use crate::vault::{ComplexFilter, complex_search, hybrid_search, search_by_tag, simple_search};

use super::{ToolContext, ToolEntry, boxed};

pub fn tools() -> Vec<ToolEntry> {
    vec![
        ToolEntry {
            name: "simple_search",
            description: "Run case-insensitive substring search across indexed note chunks, titles, and paths.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Search query string." },
                        "max_results": { "type": "integer", "default": 20, "description": "Maximum number of hits to return." }
                    },
                    "required": ["query"]
                })
            },
            call: |ctx, args| boxed(tool_simple_search(ctx, args)),
        },
        ToolEntry {
            name: "complex_search",
            description: "Filter notes using structured criteria (path_glob, regex, tag, frontmatter, modified_within_days, and/or).",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "filter_logic": {
                            "type": "object",
                            "description": "Structured ComplexFilter object with optional path_glob, regex, tag, frontmatter, modified_within_days, and, or."
                        },
                        "max_results": { "type": "integer", "default": 50, "description": "Maximum number of notes to return." }
                    },
                    "required": ["filter_logic"]
                })
            },
            call: |ctx, args| boxed(tool_complex_search(ctx, args)),
        },
        ToolEntry {
            name: "search_by_tag",
            description: "Find notes matching a tag, optionally including nested child tags (tag/...).",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "tag": { "type": "string", "description": "Tag name with or without leading '#'." },
                        "include_nested": { "type": "boolean", "default": true, "description": "Whether to match nested child tags." }
                    },
                    "required": ["tag"]
                })
            },
            call: |ctx, args| boxed(tool_search_by_tag(ctx, args)),
        },
        ToolEntry {
            name: "hybrid_search",
            description: "Run text, semantic, or weighted hybrid search over indexed note chunks.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Natural language or keyword search query." },
                        "limit": { "type": "integer", "default": 10, "description": "Maximum number of hits to return." },
                        "alpha": { "type": "number", "default": 0.5, "description": "Weight between full-text (0.0) and semantic (1.0)." }
                    },
                    "required": ["query"]
                })
            },
            call: |ctx, args| boxed(tool_hybrid_search(ctx, args)),
        },
    ]
}

async fn tool_simple_search(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let query = require_str(&map, "query")?;
    let max_results = optional_usize(&map, "max_results", 20)?;

    match simple_search(&ctx.vault, &query, max_results).await {
        Ok(hits) => Ok(CallToolResult::from_serializable(&hits)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn tool_complex_search(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let filter_val = require_object(&map, "filter_logic")?;
    let max_results = optional_usize(&map, "max_results", 50)?;

    let filter: ComplexFilter = match serde_json::from_value(filter_val) {
        Ok(filter) => filter,
        Err(err) => return Ok(CallToolResult::error(format!("invalid filter_logic: {err}"))),
    };

    match complex_search(&ctx.vault, &filter, max_results).await {
        Ok(notes) => Ok(CallToolResult::from_serializable(&notes)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn tool_search_by_tag(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let tag = require_str(&map, "tag")?;
    let include_nested = optional_bool(&map, "include_nested", true)?;

    match search_by_tag(&ctx.vault, &tag, include_nested).await {
        Ok(notes) => Ok(CallToolResult::from_serializable(&notes)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn tool_hybrid_search(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let query = require_str(&map, "query")?;
    let limit = optional_usize(&map, "limit", 10)?;
    let alpha = optional_f64(&map, "alpha", 0.5)?;
    if !alpha.is_finite() {
        return Err(RpcError::invalid_params("parameter 'alpha' must be a finite number"));
    }

    match hybrid_search(&ctx.vault, &query, limit, alpha, None).await {
        Ok(hits) => Ok(CallToolResult::from_serializable(&hits)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}
