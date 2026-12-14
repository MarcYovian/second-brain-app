use std::collections::BTreeSet;

use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::Serialize;
use serde_yaml_ng::{Mapping, Value as YamlValue};

use crate::config::VaultConfig;
use crate::http::handlers::{escape_like_pattern, tag_filter_condition, tags_from_json};
use crate::models::{Note, NoteLink, NoteTask, TaskPriority, TaskStatus};
use crate::vault::{
    IndexOutcome, VaultContext, VaultError, VaultPath, index_single_note, parse_frontmatter, remove_note, scope,
    serialize_frontmatter,
};

const DEFAULT_FOLDERS: [&str; 4] = ["00_raw/inbox", "02_wiki", "03_daily", "04_projects"];

#[laravel::query]
#[derive(Debug, Clone, Default, Serialize)]
pub struct NotesFilter {
    pub folder: Option<String>,
    pub tag: Option<String>,
    pub q: Option<String>,
}

#[laravel::query]
#[derive(Debug, Clone, Default)]
pub struct CreateNoteQuery {
    pub folder: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreNoteInput {
    #[validate(required, max_length(500))]
    pub path: String,
    pub title: Option<String>,
    #[serde(default)]
    pub content: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateNoteInput {
    #[serde(default)]
    pub content: Option<String>,
}

#[derive(Serialize)]
struct NoteSummary {
    id: i64,
    path: String,
    title: String,
    folder: String,
    tags: Vec<String>,
    modified_at: Timestamp,
}

#[derive(Serialize)]
struct NoteTreeItem {
    id: i64,
    path: String,
    title: String,
    folder: String,
}

#[derive(Serialize)]
struct NoteDetail {
    id: i64,
    path: String,
    title: String,
    folder: String,
    frontmatter: serde_json::Value,
    tags: Vec<String>,
    modified_at: Timestamp,
    indexed_at: Timestamp,
}

#[derive(Serialize)]
struct OutlinkItem {
    id: i64,
    target_path: String,
    target_note_id: Option<i64>,
    target_title: Option<String>,
    line: i32,
    context: String,
}

#[derive(Serialize)]
struct BacklinkItem {
    id: i64,
    source_note_id: i64,
    source_title: String,
    source_path: String,
    line: i32,
    context: String,
}

#[derive(Serialize)]
struct NoteTaskItem {
    id: i64,
    note_id: i64,
    line: i32,
    text: String,
    status: TaskStatus,
    priority: TaskPriority,
    due_on: Option<Date>,
}

#[derive(Serialize)]
struct NoteMapItem {
    id: i64,
    path: String,
    title: String,
}

pub async fn index(vault_config: Section<VaultConfig>, Query(filters): Query<NotesFilter>) -> laravel::Result<Page> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    index_for_vault(&ctx, filters).await
}

pub(crate) async fn index_for_vault(ctx: &VaultContext, filters: NotesFilter) -> laravel::Result<Page> {
    let clean_folder = filters
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let clean_tag = filters
        .tag
        .as_deref()
        .map(|s| s.trim().trim_start_matches('#').trim())
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let clean_q = filters
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let folder_cond = clean_folder.as_ref().map(|folder| {
        let prefix = format!("{folder}/");
        Note::folder.eq(folder.as_str()) | Note::folder.starts_with(prefix)
    });
    let tag_cond = clean_tag.as_deref().and_then(tag_filter_condition);
    let search_cond = clean_q.as_ref().map(|q| {
        let pattern = escape_like_pattern(q);
        db::raw!("(\"notes\".\"title\" ILIKE {pattern} OR \"notes\".\"path\" ILIKE {pattern})")
    });

    let filtered_rows = scope::notes(ctx)
        .when_some(folder_cond, |query, cond| query.filter(cond))
        .when_some(tag_cond, |query, cond| query.filter(cond))
        .when_some(search_cond, |query, cond| query.filter(cond))
        .order_by(Note::modified_at.desc())
        .order_by(Note::id.desc())
        .get()
        .await?;

    let notes: Vec<NoteSummary> = filtered_rows
        .into_iter()
        .map(|note| NoteSummary {
            id: note.id,
            path: note.path,
            title: note.title,
            folder: note.folder,
            tags: tags_from_json(&note.tags),
            modified_at: note.modified_at,
        })
        .collect();

    let all_rows = scope::notes(ctx).order_by(Note::path.asc()).get().await?;
    let mut folder_set = BTreeSet::new();
    let mut tag_set = BTreeSet::new();
    let mut all_notes_tree = Vec::with_capacity(all_rows.len());

    for note in all_rows {
        if !note.folder.is_empty() {
            folder_set.insert(note.folder.clone());
        }
        for tag in tags_from_json(&note.tags) {
            if !tag.is_empty() {
                tag_set.insert(tag);
            }
        }
        all_notes_tree.push(NoteTreeItem {
            id: note.id,
            path: note.path,
            title: note.title,
            folder: note.folder,
        });
    }

    let folders: Vec<String> = folder_set.into_iter().collect();
    let tags: Vec<String> = tag_set.into_iter().collect();
    let normalized_filters = NotesFilter {
        folder: clean_folder,
        tag: clean_tag,
        q: clean_q,
    };

    Ok(inertia::render(
        "Notes/Index",
        props! {
            notes,
            all_notes_tree,
            folders,
            tags,
            filters => normalized_filters,
        },
    ))
}

pub async fn create(vault_config: Section<VaultConfig>, Query(query): Query<CreateNoteQuery>) -> laravel::Result<Page> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let existing = crate::http::handlers::distinct_note_folders(&ctx).await?;
    let mut folder_set: BTreeSet<String> = DEFAULT_FOLDERS.iter().map(|s| (*s).to_string()).collect();
    folder_set.extend(existing);

    let folders: Vec<String> = folder_set.into_iter().collect();
    let default_folder = query.folder.map(|f| f.trim().to_string()).filter(|f| !f.is_empty());

    Ok(inertia::render(
        "Notes/Create",
        props! {
            folders,
            default_folder,
        },
    ))
}

pub async fn store(
    vault_config: Section<VaultConfig>,
    Valid(input): Valid<StoreNoteInput>,
) -> laravel::Result<Redirect> {
    let trimmed_path = input.path.trim();
    if trimmed_path.is_empty() {
        invalid!(path => "The path field is required.");
    }

    let candidate = if trimmed_path.to_ascii_lowercase().ends_with(".md") {
        trimmed_path.to_string()
    } else {
        format!("{trimmed_path}.md")
    };

    let vault_path = match VaultPath::new(&candidate) {
        Ok(vp) => vp,
        Err(err) => invalid!(path => err.to_string()),
    };

    if vault_path.file_stem().is_empty() || vault_path.file_name() == ".md" {
        invalid!(path => "The note filename cannot be empty.");
    }
    if vault_path.as_str().chars().count() > 255 {
        invalid!(path => "The path must not exceed 255 characters.");
    }
    if vault_path.as_str() == "04_archive/trash" || vault_path.as_str().starts_with("04_archive/trash/") {
        invalid!(path => "Cannot create notes inside the trash directory.");
    }

    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    let vault = ctx.fs();
    if let Err(err) = vault.resolve(vault_path.as_str()) {
        invalid!(path => err.to_string());
    }

    let raw_content = input.content.unwrap_or_default();
    let final_content = match apply_optional_title(&raw_content, input.title.as_deref()) {
        Ok(content) => content,
        Err(err) => invalid!(content => format!("Invalid YAML frontmatter: {err}")),
    };
    if let Err(err) = parse_frontmatter(&final_content) {
        invalid!(content => format!("Invalid YAML frontmatter: {err}"));
    }

    if let Err(err) = vault.write_atomic(vault_path.as_str(), &final_content, false) {
        match err {
            VaultError::AlreadyExists(_) => {
                invalid!(path => format!("A note already exists at {}.", vault_path.as_str()));
            }
            VaultError::InvalidPath(msg) | VaultError::PathTraversal(msg) | VaultError::ForbiddenPath(msg) => {
                invalid!(path => msg);
            }
            other => return Err(other.into()),
        }
    }

    let outcome = index_single_note(&ctx, vault_path.as_str(), true).await?;
    let note_id = match outcome {
        IndexOutcome::Indexed { note_id, .. } | IndexOutcome::Skipped { note_id } => note_id,
    };

    inertia::flash("toast", "Note created.")?;
    Ok(redirect!(show, note_id))
}

pub async fn show(vault_config: Section<VaultConfig>, note: Note) -> laravel::Result<Page> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    show_for_vault(&ctx, note).await
}

pub(crate) async fn show_for_vault(ctx: &VaultContext, note: Note) -> laravel::Result<Page> {
    if note.vault_id != ctx.id() {
        return Err(laravel::abort(404));
    }

    let vault = ctx.fs();
    let (content, missing_on_disk) = match vault.read_file(&note.path) {
        Ok(raw) => (raw, false),
        Err(VaultError::NotFound(_)) => (String::new(), true),
        Err(err) => return Err(err.into()),
    };

    let outlink_rows = scope::links(ctx)
        .with(NoteLink::target_note)
        .filter(NoteLink::source_note_id.eq(note.id))
        .order_by(NoteLink::line.asc())
        .order_by(NoteLink::id.asc())
        .get()
        .await?;

    let outlinks: Vec<OutlinkItem> = outlink_rows
        .into_iter()
        .map(|link| OutlinkItem {
            id: link.id,
            target_path: link.target_path,
            target_note_id: link.target_note_id,
            target_title: link.target_note.as_ref().map(|n| n.title.clone()),
            line: link.line,
            context: link.context,
        })
        .collect();

    let backlink_rows = scope::links(ctx)
        .with(NoteLink::source_note)
        .filter(NoteLink::target_note_id.eq(Some(note.id)))
        .order_by(NoteLink::id.asc())
        .get()
        .await?;

    let backlinks: Vec<BacklinkItem> = backlink_rows
        .into_iter()
        .map(|link| BacklinkItem {
            id: link.id,
            source_note_id: link.source_note_id,
            source_title: link.source_note.title.clone(),
            source_path: link.source_note.path.clone(),
            line: link.line,
            context: link.context,
        })
        .collect();

    let task_rows = scope::tasks(ctx)
        .filter(NoteTask::note_id.eq(note.id))
        .order_by(NoteTask::line.asc())
        .order_by(NoteTask::id.asc())
        .get()
        .await?;

    let tasks: Vec<NoteTaskItem> = task_rows
        .into_iter()
        .map(|task| NoteTaskItem {
            id: task.id,
            note_id: task.note_id,
            line: task.line,
            text: task.text,
            status: task.status,
            priority: task.priority,
            due_on: task.due_on,
        })
        .collect();

    let note_map_rows = scope::load_note_map(ctx).await?;

    let note_map: Vec<NoteMapItem> = note_map_rows
        .into_iter()
        .map(|(id, path, title)| NoteMapItem { id, path, title })
        .collect();

    let note_detail = to_note_detail(note);

    Ok(inertia::render(
        "Notes/Show",
        props! {
            note => note_detail,
            content,
            missing_on_disk,
            outlinks,
            backlinks,
            tasks,
            note_map,
        },
    ))
}

pub async fn edit(vault_config: Section<VaultConfig>, note: Note) -> laravel::Result<Page> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    edit_for_vault(&ctx, note).await
}

pub(crate) async fn edit_for_vault(ctx: &VaultContext, note: Note) -> laravel::Result<Page> {
    if note.vault_id != ctx.id() {
        return Err(laravel::abort(404));
    }

    let vault = ctx.fs();
    let (content, missing_on_disk) = match vault.read_file(&note.path) {
        Ok(raw) => (raw, false),
        Err(VaultError::NotFound(_)) => (String::new(), true),
        Err(err) => return Err(err.into()),
    };

    let note_detail = to_note_detail(note);

    Ok(inertia::render(
        "Notes/Edit",
        props! {
            note => note_detail,
            content,
            missing_on_disk,
        },
    ))
}

pub async fn update(
    vault_config: Section<VaultConfig>,
    note: Note,
    Valid(input): Valid<UpdateNoteInput>,
) -> laravel::Result<Redirect> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    update_for_vault(&ctx, note, input).await
}

pub(crate) async fn update_for_vault(
    ctx: &VaultContext,
    note: Note,
    input: UpdateNoteInput,
) -> laravel::Result<Redirect> {
    if note.vault_id != ctx.id() {
        return Err(laravel::abort(404));
    }

    let vault = ctx.fs();
    let content = input.content.unwrap_or_default();
    if let Err(err) = parse_frontmatter(&content) {
        invalid!(content => format!("Invalid YAML frontmatter: {err}"));
    }

    vault.write_atomic(&note.path, &content, true)?;
    index_single_note(ctx, &note.path, true).await?;

    inertia::flash("toast", "Note saved.")?;
    Ok(redirect!(show, &note))
}

pub async fn destroy(vault_config: Section<VaultConfig>, note: Note) -> laravel::Result<Redirect> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    destroy_for_vault(&ctx, note).await
}

pub(crate) async fn destroy_for_vault(ctx: &VaultContext, note: Note) -> laravel::Result<Redirect> {
    if note.vault_id != ctx.id() {
        return Err(laravel::abort(404));
    }

    let vault = ctx.fs();
    match vault.delete_file(&note.path, false) {
        Ok(_) | Err(VaultError::NotFound(_)) => {}
        Err(err) => return Err(err.into()),
    }

    remove_note(ctx, &note.path).await?;

    inertia::flash("toast", "Note moved to trash.")?;
    Ok(redirect!(index))
}

fn to_note_detail(note: Note) -> NoteDetail {
    NoteDetail {
        id: note.id,
        path: note.path,
        title: note.title,
        folder: note.folder,
        frontmatter: note.frontmatter,
        tags: tags_from_json(&note.tags),
        modified_at: note.modified_at,
        indexed_at: note.indexed_at,
    }
}

fn apply_optional_title(raw_content: &str, title: Option<&str>) -> Result<String, VaultError> {
    let Some(clean_title) = title.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(raw_content.to_string());
    };

    let parsed = parse_frontmatter(raw_content)?;
    let title_key = YamlValue::String("title".into());
    if parsed.has_frontmatter && parsed.frontmatter.contains_key(&title_key) {
        return Ok(raw_content.to_string());
    }

    let mut fm: Mapping = parsed.frontmatter;
    fm.insert(title_key, YamlValue::String(clean_title.to_string()));
    serialize_frontmatter(&fm, &parsed.body)
}
