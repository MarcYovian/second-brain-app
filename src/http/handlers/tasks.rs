use laravel::config::Section;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::invalid;
use serde::Serialize;

use crate::config::VaultConfig;
use crate::http::handlers::{distinct_note_folders, escape_like_pattern};
use crate::models::{Note, NoteTask, TaskPriority, TaskStatus};
use crate::vault::{VaultContext, VaultError, index_single_note, scope, toggle_task_line};

#[laravel::query]
#[derive(Debug, Clone, Default, Serialize)]
pub struct TasksFilter {
    pub priority: Option<TaskPriority>,
    pub folder: Option<String>,
    pub q: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateTaskInput {
    #[validate(required, one_of("todo", "in_progress", "done"))]
    pub status: String,
}

#[derive(Serialize)]
struct TaskListItem {
    id: i64,
    note_id: i64,
    note_title: String,
    note_path: String,
    note_folder: String,
    line: i32,
    text: String,
    status: TaskStatus,
    priority: TaskPriority,
    due_on: Option<Date>,
}

pub async fn index(vault_config: Section<VaultConfig>, Query(filters): Query<TasksFilter>) -> laravel::Result<Page> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    index_for_vault(&ctx, filters).await
}

pub(crate) async fn index_for_vault(ctx: &VaultContext, filters: TasksFilter) -> laravel::Result<Page> {
    let clean_folder = filters
        .folder
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    let clean_q = filters
        .q
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);

    let vault_id = ctx.id();
    let folder_cond = clean_folder.as_ref().map(|folder| {
        let prefix = format!("{folder}/");
        NoteTask::note.exists_where(
            Note::vault_id.eq(vault_id) & (Note::folder.eq(folder.as_str()) | Note::folder.starts_with(prefix)),
        )
    });
    let search_cond = clean_q.as_ref().map(|q| {
        let pattern = escape_like_pattern(q);
        db::raw!("\"note_tasks\".\"text\" ILIKE {pattern}")
    });

    let rows = scope::tasks(ctx)
        .with(NoteTask::note)
        .when_some(filters.priority, |query, priority| {
            query.filter(NoteTask::priority.eq(priority))
        })
        .when_some(folder_cond, |query, cond| query.filter(cond))
        .when_some(search_cond, |query, cond| query.filter(cond))
        .order_by(db::raw!("CASE \"note_tasks\".\"status\" WHEN 'done' THEN 1 ELSE 0 END"))
        .order_by(db::raw!(
            "CASE WHEN \"note_tasks\".\"due_on\" IS NULL THEN 1 ELSE 0 END"
        ))
        .order_by(NoteTask::due_on.asc())
        .order_by(db::raw!(
            "CASE \"note_tasks\".\"priority\" WHEN 'high' THEN 0 WHEN 'medium' THEN 1 ELSE 2 END"
        ))
        .order_by(NoteTask::id.asc())
        .get()
        .await?;

    let tasks: Vec<TaskListItem> = rows
        .into_iter()
        .map(|task| TaskListItem {
            id: task.id,
            note_id: task.note_id,
            note_title: task.note.title.clone(),
            note_path: task.note.path.clone(),
            note_folder: task.note.folder.clone(),
            line: task.line,
            text: task.text,
            status: task.status,
            priority: task.priority,
            due_on: task.due_on,
        })
        .collect();

    let folders = distinct_note_folders(ctx).await?;
    let normalized_filters = TasksFilter {
        priority: filters.priority,
        folder: clean_folder,
        q: clean_q,
    };

    Ok(inertia::render(
        "Tasks/Index",
        props! {
            tasks,
            filters => normalized_filters,
            folders,
        },
    ))
}

pub async fn update(
    vault_config: Section<VaultConfig>,
    note_task: NoteTask,
    Valid(input): Valid<UpdateTaskInput>,
) -> laravel::Result<Redirect> {
    let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
    update_for_vault(&ctx, note_task, input).await
}

pub(crate) async fn update_for_vault(
    ctx: &VaultContext,
    note_task: NoteTask,
    input: UpdateTaskInput,
) -> laravel::Result<Redirect> {
    if note_task.vault_id != ctx.id() {
        return Err(laravel::abort(404));
    }

    let mark = match input.status.as_str() {
        "todo" => ' ',
        "in_progress" => '/',
        "done" => 'x',
        _ => invalid!(status => "Invalid task status."),
    };

    let note = scope::notes(ctx)
        .filter(Note::id.eq(note_task.note_id))
        .first()
        .await?
        .or_abort(404)?;
    let vault = ctx.fs();

    let raw = match vault.read_file(&note.path) {
        Ok(text) => text,
        Err(VaultError::NotFound(_)) => {
            invalid!(status => "Parent note file was not found on disk.");
        }
        Err(err) => return Err(err.into()),
    };

    let line = usize::try_from(note_task.line).map_err(|_| laravel::Error::msg("invalid negative task line number"))?;

    let updated_raw = match toggle_task_line(&raw, line, mark) {
        Ok(text) => text,
        Err(VaultError::PatchTargetNotFound(msg)) => {
            invalid!(status => msg);
        }
        Err(err) => return Err(err.into()),
    };

    vault.write_atomic(&note.path, &updated_raw, true)?;
    index_single_note(ctx, &note.path, true).await?;

    inertia::flash("toast", "Task updated.")?;
    Ok(Redirect::back())
}
