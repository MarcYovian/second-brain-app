use std::collections::HashSet;

use laravel::str::Str;
use laravel::time::Dates;
use serde::Serialize;
use serde_yaml_ng::{Mapping, Value};

use crate::events::NoteWritten;
use crate::vault::{VaultContext, VaultError, serialize_frontmatter};

const MAX_SLUG_CHARS: usize = 80;
const MAX_UNIQUE_ATTEMPTS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CaptureResult {
    pub path: String,
    pub title: String,
    pub tags: Vec<String>,
}

/// Capture plain text or markdown into `00_raw/inbox/YYYY-MM-DD-<slug>.md` and dispatch `NoteWritten`.
pub async fn capture_text(
    ctx: &VaultContext,
    title: &str,
    text: &str,
    tags: &[String],
) -> laravel::Result<CaptureResult> {
    let clean_title = non_empty_trimmed(title).unwrap_or("Untitled Note");
    let now = laravel::now();
    let date_prefix = now.format("%Y-%m-%d");
    let created_iso = now.format("%Y-%m-%dT%H:%M:%SZ");
    let slug = sanitize_slug(clean_title, "note");
    let base_stem = format!("{date_prefix}-{slug}");
    let clean_tags = normalize_tags(tags);

    let mut fm = Mapping::new();
    fm.insert(Value::String("title".into()), Value::String(clean_title.to_string()));
    fm.insert(Value::String("created".into()), Value::String(created_iso));
    fm.insert(Value::String("source".into()), Value::String("api".into()));
    fm.insert(Value::String("tags".into()), tags_to_yaml(&clean_tags));

    let body = format_body(text);
    let path = write_unique_capture(ctx, "00_raw/inbox", &base_stem, &fm, &body).await?;

    Ok(CaptureResult {
        path,
        title: clean_title.to_string(),
        tags: clean_tags,
    })
}

/// Capture a web clip into `00_raw/web/YYYY-MM-DD-<slug>.md` and dispatch `NoteWritten`.
pub async fn capture_web_clip(
    ctx: &VaultContext,
    url: &str,
    title: Option<&str>,
    content: &str,
    tags: &[String],
) -> laravel::Result<CaptureResult> {
    let clean_url = url.trim();
    let resolved_title = resolve_web_clip_title(title, clean_url);
    let now = laravel::now();
    let date_prefix = now.format("%Y-%m-%d");
    let clipped_at = now.format("%Y-%m-%dT%H:%M:%SZ");
    let slug = sanitize_slug(&resolved_title, "web-clip");
    let base_stem = format!("{date_prefix}-{slug}");
    let clean_tags = normalize_tags(tags);

    let mut fm = Mapping::new();
    fm.insert(Value::String("title".into()), Value::String(resolved_title.clone()));
    fm.insert(Value::String("url".into()), Value::String(clean_url.to_string()));
    fm.insert(Value::String("clipped_at".into()), Value::String(clipped_at));
    fm.insert(Value::String("source".into()), Value::String("web-clip".into()));
    fm.insert(Value::String("tags".into()), tags_to_yaml(&clean_tags));

    let body = format_body(content);
    let path = write_unique_capture(ctx, "00_raw/web", &base_stem, &fm, &body).await?;

    Ok(CaptureResult {
        path,
        title: resolved_title,
        tags: clean_tags,
    })
}

/// Capture a Telegram message into `00_raw/inbox/YYYY-MM-DD-telegram-<id-or-ts>.md` and dispatch `NoteWritten`.
pub async fn capture_telegram(
    ctx: &VaultContext,
    text: &str,
    sender: Option<&str>,
    message_id: Option<i64>,
) -> laravel::Result<CaptureResult> {
    let now = laravel::now();
    let date_prefix = now.format("%Y-%m-%d");
    let created_iso = now.format("%Y-%m-%dT%H:%M:%SZ");
    let suffix = message_id.map_or_else(|| now.format("%H%M%S"), |id| id.to_string());
    let base_stem = format!("{date_prefix}-telegram-{suffix}");
    let title = derive_telegram_title(text);
    let tags = vec!["telegram".to_string(), "inbox".to_string()];

    let mut fm = Mapping::new();
    fm.insert(Value::String("title".into()), Value::String(title.clone()));
    fm.insert(Value::String("created".into()), Value::String(created_iso));
    fm.insert(Value::String("source".into()), Value::String("telegram".into()));
    fm.insert(Value::String("tags".into()), tags_to_yaml(&tags));
    if let Some(clean_sender) = sender.and_then(non_empty_trimmed) {
        fm.insert(Value::String("sender".into()), Value::String(clean_sender.to_string()));
    }

    let body = format_body(text);
    let path = write_unique_capture(ctx, "00_raw/inbox", &base_stem, &fm, &body).await?;

    Ok(CaptureResult { path, title, tags })
}

async fn write_unique_capture(
    ctx: &VaultContext,
    dir: &str,
    base_stem: &str,
    frontmatter: &Mapping,
    body: &str,
) -> laravel::Result<String> {
    let content = serialize_frontmatter(frontmatter, body)?;
    let vault = ctx.fs();

    for attempt in 0..MAX_UNIQUE_ATTEMPTS {
        let candidate = if attempt == 0 {
            format!("{dir}/{base_stem}.md")
        } else {
            format!("{dir}/{base_stem}-{}.md", attempt + 1)
        };

        match vault.write_atomic(&candidate, &content, false) {
            Ok(vp) => {
                let path = vp.to_string();
                NoteWritten {
                    vault_id: ctx.id(),
                    path: path.clone(),
                }
                .dispatch()
                .await?;
                return Ok(path);
            }
            Err(VaultError::AlreadyExists(_)) => continue,
            Err(err) => return Err(err.into()),
        }
    }

    Err(laravel::Error::msg(format!(
        "exhausted unique filename attempts for {dir}/{base_stem}.md"
    )))
}

fn sanitize_slug(raw: &str, fallback: &str) -> String {
    let slug = raw.ascii().slug();
    let trimmed: String = slug.chars().take(MAX_SLUG_CHARS).collect();
    let clean = trimmed.trim_matches('-');
    if clean.is_empty() {
        fallback.to_string()
    } else {
        clean.to_string()
    }
}

fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for tag in tags {
        let cleaned = tag.trim().trim_start_matches('#').trim();
        if !cleaned.is_empty() && seen.insert(cleaned.to_string()) {
            out.push(cleaned.to_string());
        }
    }
    out
}

fn tags_to_yaml(tags: &[String]) -> Value {
    Value::Sequence(tags.iter().map(|t| Value::String(t.clone())).collect())
}

fn format_body(text: &str) -> String {
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        "\n".to_string()
    } else {
        format!("\n{trimmed}\n")
    }
}

fn non_empty_trimmed(s: &str) -> Option<&str> {
    let trimmed = s.trim();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}

fn resolve_web_clip_title(title: Option<&str>, url: &str) -> String {
    if let Some(clean) = title.and_then(non_empty_trimmed) {
        return clean.to_string();
    }

    let without_scheme = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let candidate = without_scheme.trim_matches('/');
    if candidate.is_empty() {
        "Web Clip".to_string()
    } else {
        candidate.chars().take(120).collect()
    }
}

fn derive_telegram_title(text: &str) -> String {
    let first_line = text
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("Telegram Capture");
    let clipped: String = first_line.chars().take(80).collect();
    clipped.trim().to_string()
}
