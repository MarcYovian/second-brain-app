use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::Note;
use crate::vault::search::{extract_note_status, extract_note_tags};
use crate::vault::{HybridSearchOptions, SearchHit, VaultContext, hybrid_search_with_options, scope};

#[derive(Debug, Clone)]
pub struct RecallContextOptions {
    pub topic: Option<String>,
    pub recent_limit: usize,
    pub search_limit: usize,
}

impl Default for RecallContextOptions {
    fn default() -> Self {
        Self {
            topic: None,
            recent_limit: 5,
            search_limit: 5,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionNoteSummary {
    pub path: String,
    pub title: String,
    pub kind: Option<String>,
    pub status: Option<String>,
    pub folder: String,
    pub tags: Vec<String>,
    pub modified_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SessionContextBrief {
    pub vault_slug: String,
    pub vault_name: String,
    pub active_state: Option<String>,
    pub recent_handoffs: Vec<SessionNoteSummary>,
    pub topic_hits: Vec<SearchHit>,
}

/// Assemble a single-round-trip context brief for an AI agent entering or switching topics in a vault.
pub async fn recall_context(
    ctx: &VaultContext,
    options: &RecallContextOptions,
) -> laravel::Result<SessionContextBrief> {
    let recent_limit = options.recent_limit.clamp(1, 20);
    let search_limit = options.search_limit.clamp(1, 20);

    let active_state = ctx
        .fs()
        .read_file("ACTIVE_STATE.md")
        .ok()
        .filter(|content| !content.trim().is_empty());

    let candidate_notes = scope::notes(ctx)
        .order_by(Note::modified_at.desc())
        .limit(100)
        .get()
        .await?;

    let mut recent_handoffs = Vec::with_capacity(recent_limit);
    for note in candidate_notes {
        if note.folder == "04_archive" || note.folder.starts_with("04_archive/") {
            continue;
        }
        let status = extract_note_status(&note.frontmatter);
        if let Some(ref s) = status
            && matches!(s.to_ascii_lowercase().as_str(), "archived" | "superseded")
        {
            continue;
        }
        let kind = extract_note_kind(&note.frontmatter);
        if !is_episodic_note(&note.path, kind.as_deref()) {
            continue;
        }

        recent_handoffs.push(SessionNoteSummary {
            path: note.path,
            title: note.title,
            kind,
            status,
            folder: note.folder,
            tags: extract_note_tags(&note.tags),
            modified_at: note.modified_at,
        });

        if recent_handoffs.len() >= recent_limit {
            break;
        }
    }

    let topic_hits = match options.topic.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
        Some(topic) => {
            hybrid_search_with_options(ctx, topic, search_limit, 0.5, None, &HybridSearchOptions::default()).await?
        }
        None => Vec::new(),
    };

    Ok(SessionContextBrief {
        vault_slug: ctx.slug().to_string(),
        vault_name: ctx.name().to_string(),
        active_state,
        recent_handoffs,
        topic_hits,
    })
}

fn extract_note_kind(frontmatter: &serde_json::Value) -> Option<String> {
    frontmatter
        .as_object()
        .and_then(|obj| obj.get("kind"))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
}

fn is_episodic_note(path: &str, kind: Option<&str>) -> bool {
    if path.starts_with("00_raw/handoffs/") || path.contains("/handoffs/") {
        return true;
    }
    matches!(kind.map(str::to_ascii_lowercase).as_deref(), Some("handoff" | "lesson"))
}
