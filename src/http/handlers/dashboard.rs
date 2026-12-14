use laravel::auth::Authenticated;
use laravel::axum::Extension;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::Serialize;

use crate::http::handlers::tags_from_json;
use crate::models::{ApiToken, Note, NoteLink, NoteTask, TaskPriority, TaskStatus, User};
use crate::vault::{VaultContext, scope};

#[derive(Serialize)]
struct DashboardStats {
    total_notes: u64,
    total_chunks: u64,
    total_links: u64,
    broken_links: u64,
    tasks_todo: u64,
    tasks_in_progress: u64,
    tasks_done: u64,
    inbox_count: u64,
    api_tokens_count: u64,
}

#[derive(Serialize)]
struct RecentNoteItem {
    id: i64,
    path: String,
    title: String,
    folder: String,
    tags: Vec<String>,
    modified_at: Timestamp,
}

#[derive(Serialize)]
struct UpcomingTaskItem {
    id: i64,
    note_id: i64,
    note_title: String,
    note_path: String,
    line: i32,
    text: String,
    status: TaskStatus,
    priority: TaskPriority,
    due_on: Option<Date>,
}

#[derive(Serialize)]
struct FolderCount {
    folder: String,
    count: usize,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    Extension(ctx): Extension<VaultContext>,
) -> laravel::Result<Page> {
    show_for_vault(&user, &ctx).await
}

#[laravel::auth::page(home)]
pub async fn redirect_home(Authenticated(user): Authenticated<User>) -> laravel::Result<laravel::http::Redirect> {
    crate::http::handlers::vaults::redirect_to_default_vault_path(&user, "/dashboard").await
}

pub(crate) async fn show_for_vault(user: &User, ctx: &VaultContext) -> laravel::Result<Page> {
    let total_notes = scope::notes(ctx).count().await?;
    let total_chunks = scope::chunks(ctx).count().await?;
    let total_links = scope::links(ctx).count().await?;
    let broken_links = scope::links(ctx)
        .filter(NoteLink::target_note_id.is_null())
        .count()
        .await?;
    let tasks_todo = scope::tasks(ctx)
        .filter(NoteTask::status.eq(TaskStatus::Todo))
        .count()
        .await?;
    let tasks_in_progress = scope::tasks(ctx)
        .filter(NoteTask::status.eq(TaskStatus::InProgress))
        .count()
        .await?;
    let tasks_done = scope::tasks(ctx)
        .filter(NoteTask::status.eq(TaskStatus::Done))
        .count()
        .await?;
    let inbox_count = scope::notes(ctx)
        .filter(Note::folder.eq("00_raw/inbox") | Note::folder.starts_with("00_raw/inbox/"))
        .count()
        .await?;
    let api_tokens_count = ApiToken::query().filter(ApiToken::user_id.eq(user.id)).count().await?;

    let stats = DashboardStats {
        total_notes,
        total_chunks,
        total_links,
        broken_links,
        tasks_todo,
        tasks_in_progress,
        tasks_done,
        inbox_count,
        api_tokens_count,
    };

    let recent_rows = scope::notes(ctx)
        .order_by(Note::modified_at.desc())
        .order_by(Note::id.desc())
        .limit(8)
        .get()
        .await?;

    let recent_notes: Vec<RecentNoteItem> = recent_rows
        .into_iter()
        .map(|note| RecentNoteItem {
            id: note.id,
            path: note.path,
            title: note.title,
            folder: note.folder,
            tags: tags_from_json(&note.tags),
            modified_at: note.modified_at,
        })
        .collect();

    let upcoming_rows = scope::tasks(ctx)
        .with(NoteTask::note)
        .filter(NoteTask::status.ne(TaskStatus::Done))
        .order_by(db::raw!(
            "CASE WHEN \"note_tasks\".\"due_on\" IS NULL THEN 1 ELSE 0 END"
        ))
        .order_by(NoteTask::due_on.asc())
        .order_by(db::raw!(
            "CASE \"note_tasks\".\"priority\" WHEN 'high' THEN 0 WHEN 'medium' THEN 1 ELSE 2 END"
        ))
        .order_by(NoteTask::id.asc())
        .limit(8)
        .get()
        .await?;

    let upcoming_tasks: Vec<UpcomingTaskItem> = upcoming_rows
        .into_iter()
        .map(|task| UpcomingTaskItem {
            id: task.id,
            note_id: task.note_id,
            note_title: task.note.title.clone(),
            note_path: task.note.path.clone(),
            line: task.line,
            text: task.text,
            status: task.status,
            priority: task.priority,
            due_on: task.due_on,
        })
        .collect();

    let folders: Vec<FolderCount> = scope::folder_counts(ctx)
        .await?
        .into_iter()
        .map(|(folder, count)| FolderCount { folder, count })
        .collect();

    Ok(inertia::render(
        "Dashboard/Show",
        props! {
            stats,
            recent_notes,
            upcoming_tasks,
            folders,
        },
    ))
}
