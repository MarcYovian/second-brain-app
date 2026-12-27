use laravel::db::{self, Builder};
use laravel::model::{create, row};
use laravel::search::Query as SearchQuery;
use laravel::time::{Timestamp, civil::Date};

use crate::models::{
    AutomationRun, AutomationTrigger, InboxItem, InboxItemStatus, McpAuditLog, Note, NoteChunk, NoteLink, NoteTask,
    TaskPriority, TaskStatus, record_run,
};

use super::context::VaultContext;

/// Scoped `Note` query builder restricted to `ctx.id()`.
pub fn notes(ctx: &VaultContext) -> Builder<Note> {
    Note::query().filter(Note::vault_id.eq(ctx.id()))
}

/// Scoped `NoteChunk` query builder restricted to `ctx.id()`.
pub fn chunks(ctx: &VaultContext) -> Builder<NoteChunk> {
    NoteChunk::query().filter(NoteChunk::vault_id.eq(ctx.id()))
}

/// Scoped `NoteLink` query builder restricted to `ctx.id()`.
pub fn links(ctx: &VaultContext) -> Builder<NoteLink> {
    NoteLink::query().filter(NoteLink::vault_id.eq(ctx.id()))
}

/// Scoped `NoteTask` query builder restricted to `ctx.id()`.
pub fn tasks(ctx: &VaultContext) -> Builder<NoteTask> {
    NoteTask::query().filter(NoteTask::vault_id.eq(ctx.id()))
}

/// Scoped `InboxItem` query builder restricted to `ctx.id()`.
pub fn inbox_items(ctx: &VaultContext) -> Builder<InboxItem> {
    InboxItem::query().filter(InboxItem::vault_id.eq(ctx.id()))
}

/// Scoped `AutomationRun` query builder restricted to `ctx.id()`.
pub fn automation_runs(ctx: &VaultContext) -> Builder<AutomationRun> {
    AutomationRun::query().filter(AutomationRun::vault_id.eq(Some(ctx.id())))
}

/// Scoped `McpAuditLog` query builder restricted to `ctx.id()`.
pub fn audit_logs(ctx: &VaultContext) -> Builder<McpAuditLog> {
    McpAuditLog::query().filter(McpAuditLog::vault_id.eq(ctx.id()))
}

/// Scoped full-text / semantic / hybrid search query over `NoteChunk` restricted to `ctx.id()`.
pub fn search_chunks(ctx: &VaultContext, query: &str) -> SearchQuery<NoteChunk> {
    NoteChunk::search(query).filter(NoteChunk::vault_id.eq(ctx.id()))
}

pub struct NewNote<'a> {
    pub path: &'a str,
    pub title: &'a str,
    pub folder: &'a str,
    pub frontmatter: serde_json::Value,
    pub tags: serde_json::Value,
    pub content_hash: &'a str,
    pub modified_at: Timestamp,
    pub indexed_at: Timestamp,
}

pub struct NewNoteLink {
    pub source_note_id: i64,
    pub target_path: String,
    pub target_note_id: Option<i64>,
    pub line: i32,
    pub context: String,
}

pub struct NewNoteChunk {
    pub note_id: i64,
    pub position: i32,
    pub heading: String,
    pub breadcrumb: String,
    pub content: String,
}

pub struct NewNoteTask {
    pub note_id: i64,
    pub line: i32,
    pub text: String,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    pub due_on: Option<Date>,
}

pub async fn create_note(ctx: &VaultContext, new: NewNote<'_>) -> laravel::Result<Note> {
    create!(Note {
        vault_id: ctx.id(),
        path: new.path,
        title: new.title,
        folder: new.folder,
        frontmatter: new.frontmatter,
        tags: new.tags,
        content_hash: new.content_hash,
        modified_at: new.modified_at,
        indexed_at: new.indexed_at,
    })
    .await
}

pub async fn insert_chunks(ctx: &VaultContext, new_chunks: Vec<NewNoteChunk>) -> laravel::Result<()> {
    let vault_id = ctx.id();
    for chunk in new_chunks.chunks(500) {
        let rows = chunk.iter().map(|item| {
            row!(NoteChunk {
                vault_id,
                note_id: item.note_id,
                position: item.position,
                heading: item.heading.clone(),
                breadcrumb: item.breadcrumb.clone(),
                content: item.content.clone(),
            })
        });
        NoteChunk::insert(rows).await?;
    }
    Ok(())
}

pub async fn insert_links(ctx: &VaultContext, new_links: Vec<NewNoteLink>) -> laravel::Result<()> {
    let vault_id = ctx.id();
    for chunk in new_links.chunks(500) {
        let rows = chunk.iter().map(|link| {
            row!(NoteLink {
                vault_id,
                source_note_id: link.source_note_id,
                target_path: link.target_path.clone(),
                target_note_id: link.target_note_id,
                line: link.line,
                context: link.context.clone(),
            })
        });
        NoteLink::insert(rows).await?;
    }
    Ok(())
}

pub async fn insert_tasks(ctx: &VaultContext, new_tasks: Vec<NewNoteTask>) -> laravel::Result<()> {
    let vault_id = ctx.id();
    for chunk in new_tasks.chunks(500) {
        let rows = chunk.iter().map(|task| {
            row!(NoteTask {
                vault_id,
                note_id: task.note_id,
                line: task.line,
                text: task.text.clone(),
                status: task.status,
                priority: task.priority,
                due_on: task.due_on,
            })
        });
        NoteTask::insert(rows).await?;
    }
    Ok(())
}

pub async fn create_pending_inbox_item(ctx: &VaultContext, note_id: i64) -> laravel::Result<InboxItem> {
    create!(InboxItem {
        vault_id: ctx.id(),
        note_id,
        status: InboxItemStatus::Pending,
    })
    .await
}

pub async fn load_note_paths(ctx: &VaultContext) -> laravel::Result<Vec<(i64, String)>> {
    let vault_id = ctx.id();
    let rows = db::query!("SELECT id, path FROM notes WHERE vault_id = {vault_id} ORDER BY path ASC")
        .select()
        .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push((row.try_get("id")?, row.try_get("path")?));
    }
    Ok(out)
}

pub async fn load_note_map(ctx: &VaultContext) -> laravel::Result<Vec<(i64, String, String)>> {
    let vault_id = ctx.id();
    let rows = db::query!("SELECT id, path, title FROM notes WHERE vault_id = {vault_id} ORDER BY path ASC")
        .select()
        .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push((row.try_get("id")?, row.try_get("path")?, row.try_get("title")?));
    }
    Ok(out)
}

pub async fn distinct_note_folders(ctx: &VaultContext) -> laravel::Result<Vec<String>> {
    let vault_id = ctx.id();
    let rows = db::query!(
        "SELECT DISTINCT folder FROM notes WHERE vault_id = {vault_id} AND folder <> '' ORDER BY folder ASC"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(row.try_get("folder")?);
    }
    Ok(out)
}

pub async fn folder_counts(ctx: &VaultContext) -> laravel::Result<Vec<(String, usize)>> {
    let vault_id = ctx.id();
    let rows = db::query!(
        "SELECT folder, count(*)::bigint AS count FROM notes WHERE vault_id = {vault_id} GROUP BY folder ORDER BY folder ASC"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let folder: String = row.try_get("folder")?;
        let count: i64 = row.try_get("count")?;
        out.push((folder, count.max(0) as usize));
    }
    Ok(out)
}

pub async fn record_vault_run<F, Fut>(
    ctx: &VaultContext,
    name: &str,
    trigger: AutomationTrigger,
    f: F,
) -> laravel::Result<AutomationRun>
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = laravel::Result<(String, String)>>,
{
    record_run(Some(ctx.id()), name, trigger, f).await
}
