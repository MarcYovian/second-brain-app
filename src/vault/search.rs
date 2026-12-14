use std::str::FromStr;
use std::time::Duration;

use laravel::db::{self, Condition};
use laravel::model::Relation;
use laravel::search::Query as SearchQuery;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::models::{Note, NoteChunk};

use super::context::VaultContext;
use super::scope;

pub const DEFAULT_MIN_SIMILARITY: f64 = 0.20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SearchMode {
    Text,
    Semantic,
    Hybrid,
}

impl FromStr for SearchMode {
    type Err = laravel::Error;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "text" => Ok(Self::Text),
            "semantic" => Ok(Self::Semantic),
            "hybrid" => Ok(Self::Hybrid),
            other => Err(laravel::Error::msg(format!(
                "invalid search mode `{other}`: expected text, semantic, or hybrid"
            ))),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    pub note_id: i64,
    pub chunk_id: i64,
    pub path: String,
    pub title: String,
    pub heading: String,
    pub breadcrumb: String,
    pub snippet: String,
    pub folder: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplexFilter {
    #[serde(default)]
    pub path_glob: Option<String>,
    #[serde(default)]
    pub regex: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub frontmatter: Option<serde_json::Value>,
    #[serde(default)]
    pub modified_within_days: Option<i64>,
    #[serde(default)]
    pub and: Vec<ComplexFilter>,
    #[serde(default)]
    pub or: Vec<ComplexFilter>,
}

/// Run text, semantic, or weighted hybrid search over indexed `note_chunks` in `ctx`'s vault.
pub async fn hybrid_search(
    ctx: &VaultContext,
    query: &str,
    limit: usize,
    alpha: f64,
    min_similarity: Option<f64>,
) -> laravel::Result<Vec<SearchHit>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let alpha = alpha.clamp(0.0, 1.0);
    let limit = limit.clamp(1, 100) as u64;
    let sim = min_similarity.unwrap_or(DEFAULT_MIN_SIMILARITY);

    let search: SearchQuery<NoteChunk> = if alpha <= 0.0 {
        scope::search_chunks(ctx, trimmed)
    } else if alpha >= 1.0 {
        scope::search_chunks(ctx, trimmed).semantic().min_similarity(sim)
    } else {
        scope::search_chunks(ctx, trimmed)
            .hybrid()
            .weights(1.0 - alpha, alpha)
            .min_similarity(sim)
    };

    let chunks = search.with(NoteChunk::note).limit(limit).get().await?;
    Ok(chunks.into_iter().map(chunk_to_hit).collect())
}

/// Run case-insensitive substring search over chunks and note metadata in `ctx`'s vault.
pub async fn simple_search(ctx: &VaultContext, query: &str, max_results: usize) -> laravel::Result<Vec<SearchHit>> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }

    let limit = max_results.clamp(1, 100) as u64;
    let vault_id = ctx.id();
    let chunks = scope::chunks(ctx)
        .with(NoteChunk::note)
        .filter(
            NoteChunk::content.contains(trimmed)
                | NoteChunk::heading.contains(trimmed)
                | NoteChunk::breadcrumb.contains(trimmed)
                | NoteChunk::note.exists_where(
                    Note::vault_id.eq(vault_id) & (Note::title.contains(trimmed) | Note::path.contains(trimmed)),
                ),
        )
        .order_by(NoteChunk::note_id.asc())
        .order_by(NoteChunk::position.asc())
        .limit(limit)
        .get()
        .await?;

    Ok(chunks.into_iter().map(chunk_to_hit).collect())
}

/// Find notes matching a normalized tag, optionally including nested `tag/...` children, in `ctx`'s vault.
pub async fn search_by_tag(ctx: &VaultContext, tag: &str, include_nested: bool) -> laravel::Result<Vec<Note>> {
    let normalized = tag.trim().trim_start_matches('#').trim();
    if normalized.is_empty() {
        return Ok(Vec::new());
    }

    scope::notes(ctx)
        .filter(tag_condition(normalized, include_nested))
        .order_by(Note::modified_at.desc())
        .get()
        .await
}

/// Find notes matching a structured `ComplexFilter` expression in `ctx`'s vault.
pub async fn complex_search(
    ctx: &VaultContext,
    filter: &ComplexFilter,
    max_results: usize,
) -> laravel::Result<Vec<Note>> {
    let limit = max_results.clamp(1, 100) as u64;
    let condition = build_complex_condition(filter)?;

    scope::notes(ctx)
        .when_some(condition, |query, cond| query.filter(cond))
        .order_by(Note::modified_at.desc())
        .limit(limit)
        .get()
        .await
}

fn chunk_to_hit(chunk: NoteChunk) -> SearchHit {
    SearchHit {
        note_id: chunk.note_id,
        chunk_id: chunk.id,
        path: chunk.note.path.clone(),
        title: chunk.note.title.clone(),
        heading: chunk.heading,
        breadcrumb: chunk.breadcrumb,
        snippet: build_snippet(&chunk.content, 240),
        folder: chunk.note.folder.clone(),
    }
}

fn build_snippet(content: &str, max_chars: usize) -> String {
    let collapsed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= max_chars {
        return collapsed;
    }

    let take_chars = max_chars.saturating_sub(3);
    let prefix: String = collapsed.chars().take(take_chars).collect();
    format!("{}...", prefix.trim_end())
}

fn tag_condition(normalized_tag: &str, include_nested: bool) -> Condition {
    let tag_lower = normalized_tag.to_ascii_lowercase();
    if include_nested {
        let nested_prefix = format!("{tag_lower}/");
        db::raw!(
            "EXISTS (SELECT 1 FROM json_array_elements_text(\"notes\".\"tags\") AS t(val) WHERE lower(t.val) = {tag_lower} OR starts_with(lower(t.val), {nested_prefix}))"
        )
        .into()
    } else {
        db::raw!(
            "EXISTS (SELECT 1 FROM json_array_elements_text(\"notes\".\"tags\") AS t(val) WHERE lower(t.val) = {tag_lower})"
        )
        .into()
    }
}

fn build_complex_condition(filter: &ComplexFilter) -> laravel::Result<Option<Condition>> {
    let mut clauses: Vec<Condition> = Vec::new();

    if let Some(ref glob) = filter.path_glob {
        let pattern = glob_to_regex(glob.trim());
        clauses.push(db::raw!("\"notes\".\"path\" ~ {pattern}").into());
    }

    if let Some(ref pattern) = filter.regex {
        Regex::new(pattern).map_err(|err| laravel::Error::msg(format!("invalid regex `{pattern}`: {err}")))?;
        clauses.push(
            db::raw!(
                "(\"notes\".\"title\" ~ {pattern} OR EXISTS (SELECT 1 FROM note_chunks AS nc WHERE nc.vault_id = \"notes\".\"vault_id\" AND nc.note_id = \"notes\".\"id\" AND nc.content ~ {pattern}))"
            )
            .into(),
        );
    }

    if let Some(ref tag) = filter.tag {
        let normalized = tag.trim().trim_start_matches('#').trim();
        if normalized.is_empty() {
            clauses.push(db::raw!("FALSE").into());
        } else {
            clauses.push(tag_condition(normalized, true));
        }
    }

    if let Some(ref fm) = filter.frontmatter {
        if !fm.is_object() {
            return Err(laravel::Error::msg("frontmatter filter must be a JSON object"));
        }
        clauses.push(Note::frontmatter.json_contains(fm));
    }

    if let Some(days) = filter.modified_within_days {
        let clamped_days = days.clamp(0, 36_500) as u64;
        let cutoff = laravel::now().timestamp() - Duration::from_secs(clamped_days * 86_400);
        clauses.push(Note::modified_at.ge(cutoff));
    }

    if !filter.and.is_empty() {
        let mut sub = Vec::new();
        for child in &filter.and {
            if let Some(cond) = build_complex_condition(child)? {
                sub.push(cond);
            }
        }
        if !sub.is_empty() {
            clauses.push(db::all(sub));
        }
    }

    if !filter.or.is_empty() {
        let mut sub = Vec::new();
        for child in &filter.or {
            if let Some(cond) = build_complex_condition(child)? {
                sub.push(cond);
            }
        }
        if !sub.is_empty() {
            clauses.push(db::any(sub));
        }
    }

    if clauses.is_empty() {
        Ok(None)
    } else {
        Ok(Some(db::all(clauses)))
    }
}

fn glob_to_regex(glob: &str) -> String {
    let normalized = glob.replace('\\', "/");
    let chars: Vec<char> = normalized.chars().collect();
    let mut regex = String::from("^");
    let mut i = 0usize;

    while i < chars.len() {
        match chars[i] {
            '*' => {
                if i + 1 < chars.len() && chars[i + 1] == '*' {
                    if i + 2 < chars.len() && chars[i + 2] == '/' {
                        regex.push_str("(.*/)?");
                        i += 3;
                    } else {
                        regex.push_str(".*");
                        i += 2;
                    }
                } else {
                    regex.push_str("[^/]*");
                    i += 1;
                }
            }
            '?' => {
                regex.push_str("[^/]");
                i += 1;
            }
            ch @ ('.' | '+' | '(' | ')' | '[' | ']' | '{' | '}' | '^' | '$' | '|' | '\\') => {
                regex.push('\\');
                regex.push(ch);
                i += 1;
            }
            ch => {
                regex.push(ch);
                i += 1;
            }
        }
    }

    regex.push('$');
    regex
}
