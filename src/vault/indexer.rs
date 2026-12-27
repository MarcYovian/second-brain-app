use std::collections::{HashMap, HashSet};
use std::fs;

use laravel::db;
use laravel::model::update;
use laravel::time::{Timestamp, civil::Date};
use serde::Serialize;

use crate::models::{Note, NoteChunk, NoteLink, NoteTask, TaskPriority, TaskStatus};

use super::chunker::{ChunkContext, DEFAULT_MAX_CHUNK_CHARS, NoteChunkDraft, chunk_markdown_with_context};
use super::context::VaultContext;
use super::files::content_hash;
use super::frontmatter::{extract_tags, extract_title, frontmatter_to_json, parse_frontmatter};
use super::links::{ExtractedLink, extract_links, resolve_link_target};
use super::path::VaultPath;
use super::scope::{
    self, NewNote, NewNoteChunk, NewNoteLink, NewNoteTask, create_note, insert_chunks, insert_links, insert_tasks,
    load_note_paths,
};
use super::tasks::{ExtractedTask, extract_tasks};

const MAX_INDEXED_VARCHAR_CHARS: usize = 255;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IndexOutcome {
    Indexed {
        note_id: i64,
        chunks: usize,
        links: usize,
        tasks: usize,
    },
    Skipped {
        note_id: i64,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct IndexSummary {
    pub indexed: usize,
    pub skipped: usize,
    pub removed: usize,
    pub chunks: usize,
    pub links: usize,
    pub tasks: usize,
}

/// Index or update a single markdown note in the database within `ctx`'s vault.
///
/// Skips re-indexing if `content_hash` matches and `force` is false.
pub async fn index_single_note(ctx: &VaultContext, rel_path: &str, force: bool) -> laravel::Result<IndexOutcome> {
    let vault = ctx.fs();
    let (vault_path, abs_path) = vault.resolve(rel_path)?;
    let path_str = vault_path.as_str().to_string();
    let raw = vault.read_file(&path_str)?;
    let hash = content_hash(&raw);

    let existing = scope::notes(ctx).filter(Note::path.eq(&path_str)).first().await?;

    if let Some(ref note) = existing
        && note.content_hash == hash
        && !force
    {
        return Ok(IndexOutcome::Skipped { note_id: note.id });
    }

    let meta = fs::metadata(&abs_path)?;
    let modified_at = Timestamp::try_from(meta.modified()?).unwrap_or_else(|_| laravel::now().timestamp());
    let indexed_at = laravel::now().timestamp();

    let parsed = parse_frontmatter(&raw)?;
    let raw_title = extract_title(&parsed.frontmatter, &parsed.body, &path_str);
    let title = truncate_chars(&raw_title, MAX_INDEXED_VARCHAR_CHARS);
    let folder = truncate_chars(&vault_path.folder(), MAX_INDEXED_VARCHAR_CHARS);
    let frontmatter = frontmatter_to_json(&parsed.frontmatter);
    let extracted_tags = extract_tags(&parsed.frontmatter, &parsed.body);
    let tags = serde_json::json!(&extracted_tags);
    let extracted_links = extract_links(&parsed.body);
    let extracted_tasks = extract_tasks(&raw);
    let chunk_ctx = ChunkContext {
        title: &raw_title,
        folder: &folder,
        tags: &extracted_tags,
    };
    let chunk_drafts = chunk_markdown_with_context(&chunk_ctx, &raw, DEFAULT_MAX_CHUNK_CHARS);

    let chunk_count = chunk_drafts.len();
    let link_count = extracted_links.len();
    let task_count = extracted_tasks.len();
    // Defer committing `content_hash` until chunk embeddings finish syncing so retries never skip unembedded notes.
    let initial_hash = if chunk_drafts.is_empty() { hash.as_str() } else { "" };

    let note_id = db::transaction(async |_| {
        let note = match existing {
            Some(mut note) => {
                update!(note {
                    title: &title,
                    folder: &folder,
                    frontmatter: frontmatter.clone(),
                    tags: tags.clone(),
                    content_hash: initial_hash,
                    modified_at,
                    indexed_at,
                })
                .await?;
                note
            }
            None => {
                create_note(
                    ctx,
                    NewNote {
                        path: &path_str,
                        title: &title,
                        folder: &folder,
                        frontmatter: frontmatter.clone(),
                        tags: tags.clone(),
                        content_hash: initial_hash,
                        modified_at,
                        indexed_at,
                    },
                )
                .await?
            }
        };

        replace_note_chunks(ctx, note.id, &chunk_drafts).await?;
        replace_note_links(ctx, note.id, &path_str, &extracted_links).await?;
        replace_note_tasks(ctx, note.id, &extracted_tasks).await?;

        Ok::<i64, laravel::Error>(note.id)
    })
    .await?;

    if !chunk_drafts.is_empty() {
        laravel::search::sync(scope::chunks(ctx).filter(NoteChunk::note_id.eq(note_id))).await?;
        scope::notes(ctx)
            .filter(Note::id.eq(note_id))
            .update()
            .content_hash(&hash)
            .await?;
    }

    Ok(IndexOutcome::Indexed {
        note_id,
        chunks: chunk_count,
        links: link_count,
        tasks: task_count,
    })
}

/// Remove a note from the database by relative vault path within `ctx`'s vault.
///
/// Cascading FKs delete its outgoing links and tasks, and null incoming `target_note_id`s.
pub async fn remove_note(ctx: &VaultContext, rel_path: &str) -> laravel::Result<bool> {
    let vault_path = VaultPath::new(rel_path)?;
    let deleted = scope::notes(ctx)
        .filter(Note::path.eq(vault_path.as_str()))
        .delete()
        .await?;
    Ok(deleted > 0)
}

/// Rebuild or incrementally synchronize the full vault index in PostgreSQL for `ctx`'s vault.
pub async fn index_full_vault(ctx: &VaultContext, force: bool) -> laravel::Result<IndexSummary> {
    let files = ctx.fs().list_files(true, Some("md"))?;
    let disk_paths: HashSet<String> = files.iter().map(|vp| vp.as_str().to_string()).collect();

    let removed = prune_deleted_notes(ctx, &disk_paths).await?;

    let mut indexed = 0usize;
    let mut skipped = 0usize;
    for vp in &files {
        match index_single_note(ctx, vp.as_str(), force).await? {
            IndexOutcome::Indexed { .. } => indexed += 1,
            IndexOutcome::Skipped { .. } => skipped += 1,
        }
    }

    let chunks = scope::chunks(ctx).count().await? as usize;
    let links = resolve_all_note_links(ctx).await?;
    let tasks = scope::tasks(ctx).count().await? as usize;

    Ok(IndexSummary {
        indexed,
        skipped,
        removed,
        chunks,
        links,
        tasks,
    })
}

async fn prune_deleted_notes(ctx: &VaultContext, disk_paths: &HashSet<String>) -> laravel::Result<usize> {
    let existing_notes = load_note_paths(ctx).await?;
    let stale_ids: Vec<i64> = existing_notes
        .into_iter()
        .filter(|(_, path)| !disk_paths.contains(path.as_str()))
        .map(|(id, _)| id)
        .collect();

    let mut removed = 0usize;
    for chunk in stale_ids.chunks(500) {
        let deleted = scope::notes(ctx).filter(Note::id.is_in(chunk)).delete().await?;
        removed += deleted as usize;
    }

    Ok(removed)
}

async fn replace_note_chunks(ctx: &VaultContext, note_id: i64, drafts: &[NoteChunkDraft]) -> laravel::Result<()> {
    scope::chunks(ctx)
        .filter(NoteChunk::note_id.eq(note_id))
        .delete()
        .await?;

    let rows: Vec<NewNoteChunk> = drafts
        .iter()
        .map(|draft| NewNoteChunk {
            note_id,
            position: draft.position,
            heading: truncate_chars(&draft.heading, MAX_INDEXED_VARCHAR_CHARS),
            breadcrumb: truncate_chars(&draft.breadcrumb, MAX_INDEXED_VARCHAR_CHARS),
            content: draft.content.clone(),
        })
        .collect();
    insert_chunks(ctx, rows).await?;

    Ok(())
}

async fn replace_note_links(
    ctx: &VaultContext,
    note_id: i64,
    note_path: &str,
    extracted_links: &[ExtractedLink],
) -> laravel::Result<()> {
    scope::links(ctx)
        .filter(NoteLink::source_note_id.eq(note_id))
        .delete()
        .await?;

    let all_notes = load_note_paths(ctx).await?;
    let known_paths: Vec<String> = all_notes.iter().map(|(_, p)| p.clone()).collect();
    let path_to_id: HashMap<String, i64> = all_notes.into_iter().map(|(id, p)| (p, id)).collect();

    let rows: Vec<NewNoteLink> = extracted_links
        .iter()
        .map(|link| {
            let target_note_id = resolve_link_target(&link.target_path, &known_paths)
                .and_then(|resolved| path_to_id.get(&resolved).copied());
            NewNoteLink {
                source_note_id: note_id,
                target_path: truncate_chars(&link.target_path, MAX_INDEXED_VARCHAR_CHARS),
                target_note_id,
                line: link.line,
                context: link.context.clone(),
            }
        })
        .collect();
    insert_links(ctx, rows).await?;

    // Resolve previously broken links in the same vault that may now point to this note.
    let unresolved = scope::links(ctx)
        .filter(NoteLink::source_note_id.ne(note_id) & NoteLink::target_note_id.is_null())
        .get()
        .await?;

    for mut link in unresolved {
        if let Some(resolved_path) = resolve_link_target(&link.target_path, &known_paths)
            && resolved_path == note_path
        {
            update!(link {
                target_note_id: Some(note_id),
            })
            .await?;
        }
    }

    Ok(())
}

async fn replace_note_tasks(
    ctx: &VaultContext,
    note_id: i64,
    extracted_tasks: &[ExtractedTask],
) -> laravel::Result<()> {
    scope::tasks(ctx).filter(NoteTask::note_id.eq(note_id)).delete().await?;

    let rows: Vec<NewNoteTask> = extracted_tasks
        .iter()
        .map(|task| NewNoteTask {
            note_id,
            line: task.line,
            text: task.text.clone(),
            status: parse_task_status(task.status_str),
            priority: parse_task_priority(task.priority_str),
            due_on: task.due_on.as_deref().and_then(|d| d.parse::<Date>().ok()),
        })
        .collect();
    insert_tasks(ctx, rows).await?;

    Ok(())
}

async fn resolve_all_note_links(ctx: &VaultContext) -> laravel::Result<usize> {
    let all_notes = load_note_paths(ctx).await?;
    let known_paths: Vec<String> = all_notes.iter().map(|(_, p)| p.clone()).collect();
    let path_to_id: HashMap<String, i64> = all_notes.into_iter().map(|(id, p)| (p, id)).collect();

    let all_links = scope::links(ctx).get().await?;
    let total = all_links.len();

    for mut link in all_links {
        let resolved_id = resolve_link_target(&link.target_path, &known_paths)
            .and_then(|resolved| path_to_id.get(&resolved).copied());
        if link.target_note_id != resolved_id {
            update!(link {
                target_note_id: resolved_id,
            })
            .await?;
        }
    }

    Ok(total)
}

fn parse_task_status(status: &str) -> TaskStatus {
    match status {
        "done" => TaskStatus::Done,
        "in_progress" => TaskStatus::InProgress,
        _ => TaskStatus::Todo,
    }
}

fn parse_task_priority(priority: &str) -> TaskPriority {
    match priority {
        "high" => TaskPriority::High,
        "low" => TaskPriority::Low,
        _ => TaskPriority::Medium,
    }
}

fn truncate_chars(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_string();
    }
    value.chars().take(max_chars).collect()
}
