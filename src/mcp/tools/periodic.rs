use laravel::time::civil::{self, Date};
use serde::Serialize;
use serde_json::{Value, json};

use crate::mcp::protocol::{CallToolResult, RpcError, ensure_object_args, optional_i64, optional_str, optional_usize};
use crate::vault::{PeriodType, VaultError, periodic_note_path, recent_changes};

use super::{ToolContext, ToolEntry, boxed};

#[derive(Serialize)]
struct PeriodicNoteEntry {
    path: String,
    name: String,
    content: String,
}

pub fn tools() -> Vec<ToolEntry> {
    vec![
        ToolEntry {
            name: "get_periodic_note",
            description: "Read a daily, weekly, monthly, quarterly, or yearly periodic note from 03_daily/.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "period_type": {
                            "type": "string",
                            "enum": ["daily", "weekly", "monthly", "quarterly", "yearly"],
                            "default": "daily",
                            "description": "Periodic note granularity."
                        },
                        "date_str": {
                            "type": "string",
                            "default": "",
                            "description": "Optional date (YYYY-MM-DD, or YYYY-MM / YYYY). Defaults to today UTC."
                        }
                    },
                    "required": []
                })
            },
            call: |ctx, args| boxed(get_periodic_note(ctx, args)),
        },
        ToolEntry {
            name: "get_recent_periodic_notes",
            description: "Return the most recent periodic notes of a given period type from 03_daily/.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "period_type": {
                            "type": "string",
                            "enum": ["daily", "weekly", "monthly", "quarterly", "yearly"],
                            "default": "daily",
                            "description": "Periodic note granularity."
                        },
                        "limit": {
                            "type": "integer",
                            "default": 7,
                            "description": "Maximum number of periodic notes to return."
                        }
                    },
                    "required": []
                })
            },
            call: |ctx, args| boxed(get_recent_periodic_notes(ctx, args)),
        },
        ToolEntry {
            name: "get_recent_changes",
            description: "List recently modified files in the vault within the given number of days.",
            input_schema: || {
                json!({
                    "type": "object",
                    "properties": {
                        "limit": { "type": "integer", "default": 10, "description": "Maximum number of entries to return." },
                        "days": { "type": "integer", "default": 7, "description": "Lookback window in days (0 for all)." }
                    },
                    "required": []
                })
            },
            call: |ctx, args| boxed(get_recent_changes(ctx, args)),
        },
    ]
}

async fn get_periodic_note(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let period_raw = optional_str(&map, "period_type", "daily")?;
    let date_raw = optional_str(&map, "date_str", "")?;

    let period = match parse_period_type(&period_raw) {
        Ok(p) => p,
        Err(msg) => return Ok(CallToolResult::error(msg)),
    };

    let date = match parse_periodic_date(period, &date_raw) {
        Ok(d) => d,
        Err(msg) => return Ok(CallToolResult::error(msg)),
    };

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let vp = periodic_note_path(period, date);
    match vault.read_file(vp.as_str()) {
        Ok(content) => Ok(CallToolResult::from_json(json!({
            "path": vp.to_string(),
            "period_type": period,
            "content": content,
        }))),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

async fn get_recent_periodic_notes(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let period_raw = optional_str(&map, "period_type", "daily")?;
    let limit = optional_usize(&map, "limit", 7)?.clamp(1, 100);

    let period = match parse_period_type(&period_raw) {
        Ok(p) => p,
        Err(msg) => return Ok(CallToolResult::error(msg)),
    };

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let entries = match vault.list_dir("03_daily") {
        Ok(entries) => entries,
        Err(VaultError::NotFound(_)) => return Ok(CallToolResult::from_serializable(&Vec::<PeriodicNoteEntry>::new())),
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    let mut matching: Vec<_> = entries
        .into_iter()
        .filter(|entry| !entry.is_dir && matches_period_filename(period, &entry.name))
        .collect();

    matching.sort_by(|a, b| b.name.cmp(&a.name));
    matching.truncate(limit);

    let mut notes = Vec::with_capacity(matching.len());
    for entry in matching {
        let content = match vault.read_file(&entry.path) {
            Ok(c) => c,
            Err(err) => return Ok(CallToolResult::error(err.to_string())),
        };
        notes.push(PeriodicNoteEntry {
            path: entry.path,
            name: entry.name,
            content,
        });
    }

    Ok(CallToolResult::from_serializable(&notes))
}

async fn get_recent_changes(ctx: ToolContext, args: Value) -> Result<CallToolResult, RpcError> {
    let map = ensure_object_args(args)?;
    let limit = optional_usize(&map, "limit", 10)?;
    let days = optional_i64(&map, "days", 7)?;
    if days < 0 {
        return Ok(CallToolResult::error("parameter 'days' must be >= 0"));
    }

    let vault = match ctx.open_vault() {
        Ok(v) => v,
        Err(err) => return Ok(CallToolResult::error(err.to_string())),
    };

    match recent_changes(&vault, limit, days as u64) {
        Ok(changes) => Ok(CallToolResult::from_serializable(&changes)),
        Err(err) => Ok(CallToolResult::error(err.to_string())),
    }
}

fn parse_period_type(raw: &str) -> Result<PeriodType, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "daily" => Ok(PeriodType::Daily),
        "weekly" => Ok(PeriodType::Weekly),
        "monthly" => Ok(PeriodType::Monthly),
        "quarterly" => Ok(PeriodType::Quarterly),
        "yearly" => Ok(PeriodType::Yearly),
        other => Err(format!(
            "invalid period_type '{other}': expected daily, weekly, monthly, quarterly, or yearly"
        )),
    }
}

fn parse_periodic_date(period: PeriodType, raw: &str) -> Result<Date, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(laravel::now().date());
    }

    if let Ok(date) = trimmed.parse::<Date>() {
        return Ok(date);
    }

    match period {
        PeriodType::Monthly => {
            if let Some((y_str, m_str)) = trimmed.split_once('-')
                && let (Ok(year), Ok(month)) = (y_str.parse::<i16>(), m_str.parse::<i8>())
                && (1..=12).contains(&month)
            {
                return Ok(civil::date(year, month, 1));
            }
        }
        PeriodType::Yearly => {
            if let Ok(year) = trimmed.parse::<i16>()
                && trimmed.len() == 4
            {
                return Ok(civil::date(year, 1, 1));
            }
        }
        _ => {}
    }

    Err(format!(
        "invalid date_str '{trimmed}': expected YYYY-MM-DD (or matching period format)"
    ))
}

fn matches_period_filename(period: PeriodType, name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".md") else {
        return false;
    };

    let bytes = stem.as_bytes();
    match period {
        PeriodType::Daily => {
            bytes.len() == 10
                && bytes[0..4].iter().all(u8::is_ascii_digit)
                && bytes[4] == b'-'
                && bytes[5..7].iter().all(u8::is_ascii_digit)
                && bytes[7] == b'-'
                && bytes[8..10].iter().all(u8::is_ascii_digit)
        }
        PeriodType::Weekly => {
            bytes.len() == 8
                && bytes[0..4].iter().all(u8::is_ascii_digit)
                && bytes[4] == b'-'
                && bytes[5] == b'W'
                && bytes[6..8].iter().all(u8::is_ascii_digit)
        }
        PeriodType::Monthly => {
            bytes.len() == 7
                && bytes[0..4].iter().all(u8::is_ascii_digit)
                && bytes[4] == b'-'
                && bytes[5..7].iter().all(u8::is_ascii_digit)
        }
        PeriodType::Quarterly => {
            bytes.len() == 7
                && bytes[0..4].iter().all(u8::is_ascii_digit)
                && bytes[4] == b'-'
                && bytes[5] == b'Q'
                && matches!(bytes[6], b'1'..=b'4')
        }
        PeriodType::Yearly => bytes.len() == 4 && bytes.iter().all(u8::is_ascii_digit),
    }
}
