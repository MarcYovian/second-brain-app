use std::str::FromStr;

use laravel::str::Str;
use laravel::time::{Dates, civil::Date};
use serde::Serialize;
use serde_yaml_ng::{Mapping, Value};

use crate::events::NoteWritten;
use crate::vault::{Vault, VaultContext, content_hash, serialize_frontmatter};

const MAX_SLUG_CHARS: usize = 64;
const MAX_UNIQUE_ATTEMPTS: usize = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionNoteKind {
    Handoff,
    Lesson,
}

impl SessionNoteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Handoff => "handoff",
            Self::Lesson => "lesson",
        }
    }
}

impl FromStr for SessionNoteKind {
    type Err = laravel::Error;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "handoff" => Ok(Self::Handoff),
            "lesson" => Ok(Self::Lesson),
            other => Err(laravel::Error::msg(format!(
                "invalid session note kind `{other}`: expected handoff or lesson"
            ))),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SessionNoteInput {
    pub kind: SessionNoteKind,
    pub title: String,
    pub problem: String,
    pub failed_attempts: Vec<String>,
    pub resolution: String,
    pub project_slug: Option<String>,
    pub related_files: Vec<String>,
    pub tags: Vec<String>,
    pub status: String,
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionNoteResult {
    pub path: String,
    pub kind: String,
    pub content_hash: String,
}

/// Persist a structured episodic session note (handoff or negative-knowledge lesson) outside `02_wiki/`.
pub async fn save_session_note(ctx: &VaultContext, input: SessionNoteInput) -> laravel::Result<SessionNoteResult> {
    let title = input.title.trim();
    if title.is_empty() {
        return Err(laravel::Error::msg("title must not be empty"));
    }
    let problem = input.problem.trim();
    if problem.is_empty() {
        return Err(laravel::Error::msg("problem must not be empty"));
    }
    let resolution = input.resolution.trim();
    if resolution.is_empty() {
        return Err(laravel::Error::msg("resolution must not be empty"));
    }

    let status = normalize_status(&input.status)?;
    let expires_at = validate_expires_at(input.expires_at.as_deref())?;
    let project_slug = validate_project_slug(input.project_slug.as_deref())?;

    let mut normalized_tags: Vec<String> = Vec::new();
    let kind_tag = input.kind.as_str().to_string();
    normalized_tags.push(kind_tag.clone());
    for raw_tag in &input.tags {
        let cleaned = raw_tag.trim().trim_start_matches('#').trim();
        if !cleaned.is_empty()
            && !normalized_tags
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(cleaned))
        {
            normalized_tags.push(cleaned.to_string());
        }
    }

    let related_files: Vec<String> = input
        .related_files
        .iter()
        .map(|f| f.trim())
        .filter(|f| !f.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    let failed_attempts: Vec<String> = input
        .failed_attempts
        .iter()
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect();

    let mut fm = Mapping::new();
    fm.insert(Value::String("title".into()), Value::String(title.to_string()));
    fm.insert(
        Value::String("kind".into()),
        Value::String(input.kind.as_str().to_string()),
    );
    fm.insert(Value::String("status".into()), Value::String(status));
    fm.insert(Value::String("auto_synthesize".into()), Value::Bool(false));
    fm.insert(
        Value::String("tags".into()),
        Value::Sequence(normalized_tags.into_iter().map(Value::String).collect()),
    );
    if let Some(ref slug) = project_slug {
        fm.insert(Value::String("project".into()), Value::String(slug.clone()));
    }
    if let Some(ref date) = expires_at {
        fm.insert(Value::String("expires_at".into()), Value::String(date.clone()));
    }
    if !related_files.is_empty() {
        fm.insert(
            Value::String("related_files".into()),
            Value::Sequence(related_files.iter().cloned().map(Value::String).collect()),
        );
    }

    let mut body = format!("\n# {title}\n\n## Problem\n\n{problem}\n");
    if !failed_attempts.is_empty() {
        body.push_str("\n## Failed Attempts (Negative Knowledge)\n\n");
        for attempt in &failed_attempts {
            body.push_str(&format!("- {attempt}\n"));
        }
    }
    body.push_str(&format!("\n## Resolution / Next Steps\n\n{resolution}\n"));
    if !related_files.is_empty() {
        body.push_str("\n## Related Files\n\n");
        for file in &related_files {
            body.push_str(&format!("- `{file}`\n"));
        }
    }

    let content = serialize_frontmatter(&fm, &body)?;
    let hash = content_hash(&content);

    let dir = match project_slug {
        Some(ref slug) => format!("01_projects/{slug}/handoffs"),
        None => "00_raw/handoffs".to_string(),
    };
    let date_prefix = laravel::now().format("%Y-%m-%d");
    let target_path = unique_session_note_path(ctx.fs(), &dir, &date_prefix, title)?;

    let vp = ctx.fs().write_atomic(&target_path, &content, false)?;
    let path = vp.to_string();

    (NoteWritten {
        vault_id: ctx.id(),
        path: path.clone(),
    })
    .dispatch()
    .await?;

    Ok(SessionNoteResult {
        path,
        kind: kind_tag,
        content_hash: hash,
    })
}

fn normalize_status(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let effective = if trimmed.is_empty() { "active" } else { trimmed.as_str() };
    match effective {
        "active" | "resolved" | "superseded" => Ok(effective.to_string()),
        other => Err(laravel::Error::msg(format!(
            "invalid status `{other}`: expected active, resolved, or superseded"
        ))),
    }
}

fn validate_expires_at(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let parsed = Date::from_str(value)
        .map_err(|_| laravel::Error::msg(format!("invalid expires_at `{value}`: expected YYYY-MM-DD")))?;
    Ok(Some(parsed.to_string()))
}

fn validate_project_slug(raw: Option<&str>) -> laravel::Result<Option<String>> {
    let Some(value) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if value.contains("..")
        || value.contains('/')
        || value.contains('\\')
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return Err(laravel::Error::msg(format!(
            "invalid project_slug `{value}`: must contain only ASCII letters, digits, '-' or '_'"
        )));
    }
    Ok(Some(value.to_ascii_lowercase()))
}

fn unique_session_note_path(vault: &Vault, dir: &str, date_prefix: &str, title: &str) -> laravel::Result<String> {
    let raw_slug = title.ascii().slug();
    let trimmed: String = raw_slug.chars().take(MAX_SLUG_CHARS).collect();
    let clean = trimmed.trim_matches('-');
    let slug = if clean.is_empty() {
        "session-note".to_string()
    } else {
        clean.to_string()
    };

    let base = format!("{dir}/{date_prefix}-{slug}.md");
    if !vault.resolve(&base).is_ok_and(|(_, abs)| abs.exists()) {
        return Ok(base);
    }

    for suffix in 2..=MAX_UNIQUE_ATTEMPTS {
        let candidate = format!("{dir}/{date_prefix}-{slug}-{suffix}.md");
        if !vault.resolve(&candidate).is_ok_and(|(_, abs)| abs.exists()) {
            return Ok(candidate);
        }
    }

    Err(laravel::Error::msg(format!(
        "could not allocate unique session note path in {dir}"
    )))
}
