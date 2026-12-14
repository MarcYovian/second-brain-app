use std::collections::HashSet;

use laravel::http::client;
use serde_json::json;

use crate::config::TelegramConfig;
use crate::models::{AutomationRun, AutomationTrigger, InboxItemStatus, Note, NoteTask, TaskPriority, TaskStatus};
use crate::vault::{VaultContext, scope};

/// Send a plain/markdown message to the configured Telegram chat.
///
/// Returns `Ok(false)` without network I/O if `TELEGRAM_BOT_TOKEN` or `TELEGRAM_ALLOWED_CHAT_ID` is empty.
pub async fn send_telegram_message(text: &str) -> laravel::Result<bool> {
    let config = laravel::config();
    let telegram = config.section::<TelegramConfig>();
    let token = telegram.bot_token.trim();
    let chat_id = telegram.allowed_chat_id.trim();

    if token.is_empty() || chat_id.is_empty() {
        return Ok(false);
    }

    let url = format!("https://api.telegram.org/bot{token}/sendMessage");
    client::post(&url)
        .redact_url()
        .json(json!({
            "chat_id": chat_id,
            "text": text,
        }))
        .ensure_successful()
        .await?;

    Ok(true)
}

/// Build and send the daily briefing via Telegram for `ctx`'s vault, recording an automation run.
pub async fn run(ctx: &VaultContext, trigger: AutomationTrigger) -> laravel::Result<AutomationRun> {
    scope::record_vault_run(ctx, "reminder:send", trigger, || async {
        let today = laravel::now().date();

        let due_tasks = scope::tasks(ctx)
            .with(NoteTask::note)
            .filter(NoteTask::status.ne(TaskStatus::Done) & !NoteTask::due_on.is_null() & NoteTask::due_on.le(today))
            .order_by(NoteTask::due_on.asc())
            .order_by(NoteTask::id.asc())
            .get()
            .await?;

        let high_priority_tasks = scope::tasks(ctx)
            .with(NoteTask::note)
            .filter(NoteTask::status.ne(TaskStatus::Done) & NoteTask::priority.eq(TaskPriority::High))
            .order_by(NoteTask::due_on.asc())
            .order_by(NoteTask::id.asc())
            .limit(5)
            .get()
            .await?;

        let pending_inbox_count = count_pending_inbox_notes(ctx).await?;

        let mut lines = vec![
            format!("Second Brain Daily Briefing [{}] ({today})", ctx.slug()),
            String::new(),
            format!("Overdue / Due Today ({}):", due_tasks.len()),
        ];

        if due_tasks.is_empty() {
            lines.push("- None".to_string());
        } else {
            for task in due_tasks.iter().take(10) {
                let due_str = task.due_on.map_or_else(String::new, |d| d.to_string());
                lines.push(format!("- [{}] {} ({})", due_str, task.text, task.note.title));
            }
        }

        lines.push(String::new());
        lines.push(format!("Top High-Priority Open Tasks ({}):", high_priority_tasks.len()));
        if high_priority_tasks.is_empty() {
            lines.push("- None".to_string());
        } else {
            for task in &high_priority_tasks {
                let due_suffix = task.due_on.map_or_else(String::new, |d| format!(" [due: {d}]"));
                lines.push(format!("- {}{} ({})", task.text, due_suffix, task.note.title));
            }
        }

        lines.push(String::new());
        lines.push(format!("Pending Inbox Notes: {pending_inbox_count}"));

        let briefing = lines.join("\n");
        let sent = send_telegram_message(&briefing).await?;

        let summary = if sent {
            format!(
                "Daily reminder sent via Telegram (due/overdue: {}, high_priority: {}, pending_inbox: {pending_inbox_count})",
                due_tasks.len(),
                high_priority_tasks.len(),
            )
        } else {
            format!(
                "Skipped (dry-run: Telegram credentials not configured; due/overdue: {}, high_priority: {}, pending_inbox: {pending_inbox_count})",
                due_tasks.len(),
                high_priority_tasks.len(),
            )
        };

        Ok((summary, briefing))
    })
    .await
}

async fn count_pending_inbox_notes(ctx: &VaultContext) -> laravel::Result<usize> {
    let inbox_notes = scope::notes(ctx)
        .filter(Note::path.starts_with("00_raw/inbox/"))
        .get()
        .await?;
    let inbox_items = scope::inbox_items(ctx).get().await?;

    let mut non_pending_note_ids = HashSet::new();
    let mut pending_note_ids = HashSet::new();
    for item in &inbox_items {
        match item.status {
            InboxItemStatus::Pending => {
                pending_note_ids.insert(item.note_id);
            }
            InboxItemStatus::Synthesized | InboxItemStatus::Skipped => {
                non_pending_note_ids.insert(item.note_id);
            }
        }
    }

    let mut count = pending_note_ids.len();
    for note in inbox_notes {
        if !pending_note_ids.contains(&note.id) && !non_pending_note_ids.contains(&note.id) {
            count += 1;
        }
    }

    Ok(count)
}
