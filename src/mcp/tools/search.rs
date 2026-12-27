use serde_json::{Value, json};

use crate::actions::context_recall::{RecallContextOptions, recall_context};
use crate::mcp::protocol::{
    CallToolResult, RpcError, ensure_object_args, optional_bool, optional_f64, optional_opt_i64, optional_opt_str,
    optional_opt_string_array, optional_usize, require_object, require_str,
};
use crate::vault::{
    ComplexFilter, HybridSearchOptions, complex_search, hybrid_search_with_options, search_by_tag, simple_search,
};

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
            description: "Run text, semantic, or weighted hybrid search over indexed note chunks with optional filtering and deduplication.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Natural language or keyword search query." },
                        "limit": { "type": "integer", "default": 10, "description": "Maximum number of hits to return." },
                        "alpha": { "type": "number", "default": 0.5, "description": "Weight between full-text (0.0) and semantic (1.0)." },
                        "folder": { "type": "string", "description": "Optional relative folder prefix filter (e.g. 01_projects/app)." },
                        "exclude_archive": { "type": "boolean", "default": true, "description": "Exclude notes under 04_archive/ by default." },
                        "tag": { "type": "string", "description": "Optional tag filter (matches exact or nested tag/...)." },
                        "modified_within_days": { "type": "integer", "description": "Optional recency filter in days." },
                        "exclude_statuses": {
                            "type": "array",
                            "items": { "type": "string" },
                            "default": ["superseded", "archived"],
                            "description": "Frontmatter status values to exclude (pass [] to disable)."
                        },
                        "dedupe_by_note": { "type": "boolean", "default": true, "description": "Return at most one highest-ranked hit per note." },
                        "recency_boost": { "type": "boolean", "default": false, "description": "Apply lightweight freshness weighting favoring recently modified notes." }
                    },
                    "required": ["query"]
                })
            },
            call: |ctx, args| boxed(tool_hybrid_search(ctx, args)),
        },
        ToolEntry {
            name: "recall_context",
            description: "Return ACTIVE_STATE.md, recent session handoffs/lessons, and optional topic search hits in one call.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "topic": { "type": "string", "description": "Optional topic or query to search relevant notes." },
                        "recent_limit": { "type": "integer", "default": 5, "description": "Max recent handoff/lesson notes to include (1-20)." },
                        "search_limit": { "type": "integer", "default": 5, "description": "Max topic search hits to include when topic is provided (1-20)." }
                    },
                    "required": []
                })
            },
            call: |ctx, args| boxed(tool_recall_context(ctx, args)),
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

    let defaults = HybridSearchOptions::default();
    let options = HybridSearchOptions {
        folder: optional_opt_str(&map, "folder")?,
        exclude_archive: optional_bool(&map, "exclude_archive", defaults.exclude_archive)?,
        tag: optional_opt_str(&map, "tag")?,
        modified_within_days: optional_opt_i64(&map, "modified_within_days")?,
        exclude_statuses: optional_opt_string_array(&map, "exclude_statuses")?.unwrap_or(defaults.exclude_statuses),
        dedupe_by_note: optional_bool(&map, "dedupe_by_note", defaults.dedupe_by_note)?,
        recency_boost: optional_bool(&map, "recency_boost", defaults.recency_boost)?,
    };

    match hybrid_search_with_options(&ctx.vault, &query, limit, alpha, None, &options).await {
        Ok(hits) => Ok(CallToolResult::from_serializable(&hits)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn tool_recall_context(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let options = RecallContextOptions {
        topic: optional_opt_str(&map, "topic")?,
        recent_limit: optional_usize(&map, "recent_limit", 5)?,
        search_limit: optional_usize(&map, "search_limit", 5)?,
    };

    match recall_context(&ctx.vault, &options).await {
        Ok(brief) => Ok(CallToolResult::from_serializable(&brief)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}
