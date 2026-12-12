use std::sync::LazyLock;

use laravel::time::civil::Date;
use regex::Regex;
use serde::Serialize;
use serde_yaml_ng::Value;

use super::frontmatter::{detect_fence_toggle, parse_frontmatter};
use super::path::VaultError;

static TASK_LINE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\s*[-*]\s+\[)([ xX/])(\](?:\s+(.*)|\s*))$").expect("task regex"));
static PRIORITY_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:\[(high|medium|low)\]|!(high|medium|low)\b|priority\s*:\s*(high|medium|low)\b)")
        .expect("priority regex")
});
static DUE_DATE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:due\s*:\s*|📅\s*)(\d{4}-\d{2}-\d{2})").expect("due date regex"));

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExtractedTask {
    pub line: i32,
    pub text: String,
    pub status_str: &'static str,
    pub priority_str: &'static str,
    pub due_on: Option<String>,
}

/// Extract markdown tasks (`- [ ]`, `- [x]`, `- [/]`) with 1-based file line numbers.
pub fn extract_tasks(raw: &str) -> Vec<ExtractedTask> {
    let default_priority = parse_frontmatter(raw)
        .ok()
        .and_then(|parsed| {
            parsed
                .frontmatter
                .get(Value::String("priority".into()))
                .and_then(Value::as_str)
                .and_then(normalize_priority)
        })
        .unwrap_or("medium");

    let mut tasks = Vec::new();
    let mut in_fence = false;
    let mut fence_char = '`';

    for (idx, line) in raw.lines().enumerate() {
        if let Some(fc) = detect_fence_toggle(line, in_fence, fence_char) {
            in_fence = !in_fence;
            fence_char = fc;
            continue;
        }
        if in_fence {
            continue;
        }

        let Some(cap) = TASK_LINE_RE.captures(line) else {
            continue;
        };

        let mark = cap.get(2).map(|m| m.as_str()).unwrap_or(" ");
        let status_str = match mark {
            "x" | "X" => "done",
            "/" => "in_progress",
            _ => "todo",
        };

        let text = cap.get(4).map(|m| m.as_str().trim().to_string()).unwrap_or_default();

        let priority_str = parse_inline_priority(&text).unwrap_or(default_priority);
        let due_on = parse_due_date(&text);

        tasks.push(ExtractedTask {
            line: (idx + 1) as i32,
            text,
            status_str,
            priority_str,
            due_on,
        });
    }

    tasks
}

/// Toggle a markdown task checkbox on a 1-based line number (`' '`, `'x'`, `'X'`, or `'/'`).
pub fn toggle_task_line(raw: &str, line_1based: usize, new_mark: char) -> Result<String, VaultError> {
    if !matches!(new_mark, ' ' | 'x' | 'X' | '/') {
        return Err(VaultError::InvalidPath(format!(
            "invalid task checkbox mark: {new_mark}"
        )));
    }
    if line_1based == 0 {
        return Err(VaultError::PatchTargetNotFound("task line number must be >= 1".into()));
    }

    let trailing_nl = raw.ends_with('\n');
    let mut lines: Vec<String> = raw.lines().map(ToString::to_string).collect();
    let idx = line_1based - 1;

    let Some(target_line) = lines.get(idx) else {
        return Err(VaultError::PatchTargetNotFound(format!(
            "line {line_1based} out of bounds"
        )));
    };

    let Some(cap) = TASK_LINE_RE.captures(target_line) else {
        return Err(VaultError::PatchTargetNotFound(format!(
            "line {line_1based} is not a markdown task"
        )));
    };

    let prefix = cap.get(1).map(|m| m.as_str()).unwrap_or("");
    let suffix = cap.get(3).map(|m| m.as_str()).unwrap_or("");
    lines[idx] = format!("{prefix}{new_mark}{suffix}");

    let mut out = lines.join("\n");
    if trailing_nl && !out.is_empty() {
        out.push('\n');
    }
    Ok(out)
}

fn parse_inline_priority(text: &str) -> Option<&'static str> {
    let cap = PRIORITY_RE.captures(text)?;
    let matched = cap.get(1).or(cap.get(2)).or(cap.get(3))?;
    normalize_priority(matched.as_str())
}

fn normalize_priority(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "high" => Some("high"),
        "medium" => Some("medium"),
        "low" => Some("low"),
        _ => None,
    }
}

fn parse_due_date(text: &str) -> Option<String> {
    let cap = DUE_DATE_RE.captures(text)?;
    let date_str = cap.get(1)?.as_str();
    date_str.parse::<Date>().ok().map(|d| d.to_string())
}
