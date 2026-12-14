use laravel::time::{Dates, ToSpan};
use serde_yaml_ng::{Mapping, Value};

use crate::models::{AutomationRun, AutomationTrigger, Note, NoteTask, TaskStatus};
use crate::vault::{
    PatchMode, PeriodType, VaultContext, VaultError, index_single_note, patch_markdown, periodic_note_path, scope,
    serialize_frontmatter,
};

const WEEKLY_REVIEW_HEADING: &str = "## Weekly Review";

/// Generate or update the current weekly periodic note with task stats and recent notes.
pub async fn run(ctx: &VaultContext, trigger: AutomationTrigger) -> laravel::Result<AutomationRun> {
    scope::record_vault_run(ctx, "review:weekly", trigger, || async {
        let vault = ctx.fs();
        let now = laravel::now();
        let today = now.date();
        let seven_days_ago = now.minus(7.days()).timestamp();
        let iso = today.iso_week_date();
        let week_label = format!("{:04}-W{:02}", iso.year(), iso.week());

        let tasks = scope::tasks(ctx)
            .with(NoteTask::note)
            .order_by(NoteTask::due_on.asc())
            .order_by(NoteTask::id.asc())
            .get()
            .await?;

        let mut todo_count = 0usize;
        let mut in_progress_count = 0usize;
        let mut done_count = 0usize;
        let mut stalled_or_overdue = Vec::new();

        for task in &tasks {
            match task.status {
                TaskStatus::Todo => todo_count += 1,
                TaskStatus::InProgress => in_progress_count += 1,
                TaskStatus::Done => done_count += 1,
            }

            if task.status == TaskStatus::Done {
                continue;
            }

            let is_overdue = task.due_on.is_some_and(|due| due < today);
            let is_stalled = task.due_on.is_none()
                && (task.status == TaskStatus::InProgress || task.note.modified_at < seven_days_ago);

            if is_overdue || is_stalled {
                let kind = if is_overdue { "overdue" } else { "stalled" };
                let due_suffix = task.due_on.map_or_else(String::new, |d| format!(" (due: {d})"));
                stalled_or_overdue.push(format!(
                    "- [{kind}] {} - [[{}]]{due_suffix}",
                    task.text, task.note.path
                ));
            }
        }

        let recent_notes = scope::notes(ctx)
            .filter(Note::modified_at.ge(seven_days_ago))
            .order_by(Note::modified_at.desc())
            .order_by(Note::path.asc())
            .get()
            .await?;

        let section_body = build_section_body(
            todo_count,
            in_progress_count,
            done_count,
            &stalled_or_overdue,
            &recent_notes,
        );

        let weekly_vp = periodic_note_path(PeriodType::Weekly, today);
        let weekly_path = weekly_vp.as_str().to_string();

        let updated_content = match vault.read_file(&weekly_path) {
            Ok(existing) => match patch_markdown(&existing, WEEKLY_REVIEW_HEADING, &section_body, PatchMode::ReplaceSection) {
                Ok(patched) => patched,
                Err(VaultError::PatchTargetNotFound(_)) => {
                    let trimmed = existing.trim_end();
                    if trimmed.is_empty() {
                        format!("{WEEKLY_REVIEW_HEADING}\n\n{section_body}\n")
                    } else {
                        format!("{trimmed}\n\n{WEEKLY_REVIEW_HEADING}\n\n{section_body}\n")
                    }
                }
                Err(err) => return Err(err.into()),
            },
            Err(VaultError::NotFound(_)) => {
                let mut fm = Mapping::new();
                fm.insert(
                    Value::String("title".into()),
                    Value::String(format!("Weekly Review {week_label}")),
                );
                fm.insert(
                    Value::String("tags".into()),
                    Value::Sequence(vec![Value::String("review".into()), Value::String("weekly".into())]),
                );
                fm.insert(Value::String("period".into()), Value::String("weekly".into()));

                let body = format!("\n# Weekly Review {week_label}\n\n{WEEKLY_REVIEW_HEADING}\n\n{section_body}\n");
                serialize_frontmatter(&fm, &body)?
            }
            Err(err) => return Err(err.into()),
        };

        vault.write_atomic(&weekly_path, &updated_content, true)?;
        index_single_note(ctx, &weekly_path, true).await?;

        let summary = format!(
            "Weekly review written to {weekly_path} (todo: {todo_count}, in_progress: {in_progress_count}, done: {done_count}, stalled/overdue: {}, recent_notes: {})",
            stalled_or_overdue.len(),
            recent_notes.len(),
        );
        let output = format!("{WEEKLY_REVIEW_HEADING}\n\n{section_body}\n");

        Ok((summary, output))
    })
    .await
}

fn build_section_body(
    todo_count: usize,
    in_progress_count: usize,
    done_count: usize,
    stalled_or_overdue: &[String],
    recent_notes: &[Note],
) -> String {
    let total = todo_count + in_progress_count + done_count;
    let mut lines = vec![
        "### Task Statistics".to_string(),
        format!("- Todo: {todo_count}"),
        format!("- In Progress: {in_progress_count}"),
        format!("- Done: {done_count}"),
        format!("- Total: {total}"),
        String::new(),
        "### Stalled & Overdue Tasks".to_string(),
    ];

    if stalled_or_overdue.is_empty() {
        lines.push("- None".to_string());
    } else {
        lines.extend(stalled_or_overdue.iter().cloned());
    }

    lines.push(String::new());
    lines.push("### Recently Modified Notes (Last 7 Days)".to_string());

    if recent_notes.is_empty() {
        lines.push("- None".to_string());
    } else {
        for note in recent_notes {
            let mod_date = note.modified_at.format("%Y-%m-%d");
            lines.push(format!("- [[{}]] ({}) - {mod_date}", note.path, note.title));
        }
    }

    lines.join("\n")
}
