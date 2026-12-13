use std::collections::{HashMap, HashSet};
use std::fs;

use laravel::db;
use laravel::model::{create, row, update};
use laravel::time::{Timestamp, civil::Date};
use serde::Serialize;

use crate::models::{Note, NoteChunk, NoteLink, NoteTask, TaskPriority, TaskStatus};

use super::chunker::{DEFAULT_MAX_CHUNK_CHARS, NoteChunkDraft, chunk_markdown};
use super::files::content_hash;
use super::frontmatter::{extract_tags, extract_title, frontmatter_to_json, parse_frontmatter};
use super::links::{ExtractedLink, extract_links, resolve_link_target};
use super::path::{Vault, VaultPath};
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

/// Index or update a single markdown note in the database.
///
/// Skips re-indexing if `content_hash` matches and `force` is false.
pub async fn index_single_note(vault: &Vault, rel_path: &str, force: bool) -> laravel::Result<IndexOutcome> {
    let (vault_path, abs_path) = vault.resolve(rel_path)?;
    let path_str = vault_path.as_str().to_string();
    let raw = vault.read_file(&path_str)?;
    let hash = content_hash(&raw);

    let existing = Note::query().filter(Note::path.eq(&path_str)).first().await?;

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
    let tags = serde_json::json!(extract_tags(&parsed.frontmatter, &parsed.body));
    let extracted_links = extract_links(&parsed.body);
    let extracted_tasks = extract_tasks(&raw);
    let chunk_drafts = chunk_markdown(&raw_title, &raw, DEFAULT_MAX_CHUNK_CHARS);

    let chunk_count = chunk_drafts.len();
    let link_count = extracted_links.len();
    let task_count = extracted_tasks.len();

    let note_id = db::transaction(async |_| {
        let note = match existing {
            Some(mut note) => {
                update!(note {
                    title: &title,
                    folder: &folder,
                    frontmatter: frontmatter.clone(),
                    tags: tags.clone(),
                    content_hash: &hash,
                    modified_at,
                    indexed_at,
                })
                .await?;
                note
            }
            None => {
                create!(Note {
                    path: &path_str,
                    title: &title,
                    folder: &folder,
                    frontmatter: frontmatter.clone(),
                    tags: tags.clone(),
                    content_hash: &hash,
                    modified_at,
                    indexed_at,
                })
                .await?
            }
        };

        replace_note_chunks(note.id, &chunk_drafts).await?;
        replace_note_links(note.id, &path_str, &extracted_links).await?;
        replace_note_tasks(note.id, &extracted_tasks).await?;

        Ok::<i64, laravel::Error>(note.id)
    })
    .await?;

    Ok(IndexOutcome::Indexed {
        note_id,
        chunks: chunk_count,
        links: link_count,
        tasks: task_count,
    })
}

/// Remove a note from the database by relative vault path.
///
/// Cascading FKs delete its outgoing links and tasks, and null incoming `target_note_id`s.
pub async fn remove_note(rel_path: &str) -> laravel::Result<bool> {
    let vault_path = VaultPath::new(rel_path)?;
    let deleted = Note::query()
        .filter(Note::path.eq(vault_path.as_str()))
        .delete()
        .await?;
    Ok(deleted > 0)
}

/// Rebuild or incrementally synchronize the full vault index in PostgreSQL.
pub async fn index_full_vault(vault: &Vault, force: bool) -> laravel::Result<IndexSummary> {
    let files = vault.list_files(true, Some("md"))?;
    let disk_paths: HashSet<String> = files.iter().map(|vp| vp.as_str().to_string()).collect();

    let removed = prune_deleted_notes(&disk_paths).await?;

    let mut indexed = 0usize;
    let mut skipped = 0usize;
    for vp in &files {
        match index_single_note(vault, vp.as_str(), force).await? {
            IndexOutcome::Indexed { .. } => indexed += 1,
            IndexOutcome::Skipped { .. } => skipped += 1,
        }
    }

    let chunks = NoteChunk::query().count().await? as usize;
    let links = resolve_all_note_links().await?;
    let tasks = NoteTask::query().count().await? as usize;

    Ok(IndexSummary {
        indexed,
        skipped,
        removed,
        chunks,
        links,
        tasks,
    })
}

async fn prune_deleted_notes(disk_paths: &HashSet<String>) -> laravel::Result<usize> {
    let existing_notes = load_note_paths().await?;
    let stale_ids: Vec<i64> = existing_notes
        .into_iter()
        .filter(|(_, path)| !disk_paths.contains(path.as_str()))
        .map(|(id, _)| id)
        .collect();

    let mut removed = 0usize;
    for chunk in stale_ids.chunks(500) {
        let deleted = Note::query().filter(Note::id.is_in(chunk)).delete().await?;
        removed += deleted as usize;
    }

    Ok(removed)
}

async fn replace_note_chunks(note_id: i64, drafts: &[NoteChunkDraft]) -> laravel::Result<()> {
    NoteChunk::query()
        .filter(NoteChunk::note_id.eq(note_id))
        .delete()
        .await?;

    for draft in drafts {
        let heading = truncate_chars(&draft.heading, MAX_INDEXED_VARCHAR_CHARS);
        let breadcrumb = truncate_chars(&draft.breadcrumb, MAX_INDEXED_VARCHAR_CHARS);
        create!(NoteChunk {
            note_id,
            position: draft.position,
            heading: &heading,
            breadcrumb: &breadcrumb,
            content: &draft.content,
        })
        .await?;
    }

    Ok(())
}

async fn replace_note_links(note_id: i64, note_path: &str, extracted_links: &[ExtractedLink]) -> laravel::Result<()> {
    NoteLink::query()
        .filter(NoteLink::source_note_id.eq(note_id))
        .delete()
        .await?;

    let all_notes = load_note_paths().await?;
    let known_paths: Vec<String> = all_notes.iter().map(|(_, p)| p.clone()).collect();
    let path_to_id: HashMap<String, i64> = all_notes.into_iter().map(|(id, p)| (p, id)).collect();

    for chunk in extracted_links.chunks(500) {
        let rows = chunk.iter().map(|link| {
            let target_note_id = resolve_link_target(&link.target_path, &known_paths)
                .and_then(|resolved| path_to_id.get(&resolved).copied());
            row!(NoteLink {
                source_note_id: note_id,
                target_path: truncate_chars(&link.target_path, MAX_INDEXED_VARCHAR_CHARS),
                target_note_id,
                line: link.line,
                context: link.context.clone(),
            })
        });
        NoteLink::insert(rows).await?;
    }

    // Resolve previously broken links that may now point to this note.
    let unresolved = NoteLink::query()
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

async fn replace_note_tasks(note_id: i64, extracted_tasks: &[ExtractedTask]) -> laravel::Result<()> {
    NoteTask::query().filter(NoteTask::note_id.eq(note_id)).delete().await?;

    for chunk in extracted_tasks.chunks(500) {
        let rows = chunk.iter().map(|task| {
            row!(NoteTask {
                note_id,
                line: task.line,
                text: task.text.clone(),
                status: parse_task_status(task.status_str),
                priority: parse_task_priority(task.priority_str),
                due_on: task.due_on.as_deref().and_then(|d| d.parse::<Date>().ok()),
            })
        });
        NoteTask::insert(rows).await?;
    }

    Ok(())
}

async fn resolve_all_note_links() -> laravel::Result<usize> {
    let all_notes = load_note_paths().await?;
    let known_paths: Vec<String> = all_notes.iter().map(|(_, p)| p.clone()).collect();
    let path_to_id: HashMap<String, i64> = all_notes.into_iter().map(|(id, p)| (p, id)).collect();

    let all_links = NoteLink::all().await?;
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

async fn load_note_paths() -> laravel::Result<Vec<(i64, String)>> {
    db::table("notes").select(["id", "path"]).get::<(i64, String)>().await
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
