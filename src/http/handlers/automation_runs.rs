use laravel::config::Section;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use serde::Serialize;

use crate::actions::{daily_reminder, inbox_synthesis, vault_lint, vault_sync, weekly_review};
use crate::config::VaultConfig;
use crate::models::{AutomationRun, AutomationStatus, AutomationTrigger, InboxItem, InboxItemStatus};
use crate::vault::Vault;

const RUNNABLE_AUTOMATIONS: [&str; 5] = [
    "vault:lint",
    "inbox:synthesize",
    "review:weekly",
    "reminder:send",
    "vault:sync",
];

struct AutomationSpec {
    name: &'static str,
    label: &'static str,
    description: &'static str,
    schedule_utc: &'static str,
    schedule_wib: &'static str,
}

const AUTOMATION_SPECS: [AutomationSpec; 5] = [
    AutomationSpec {
        name: "vault:lint",
        label: "Vault Lint",
        description: "Inspect frontmatter, folder INDEX.md coverage, broken wikilinks, orphan notes, and stale projects.",
        schedule_utc: "Daily 20:00 UTC",
        schedule_wib: "Daily 03:00 WIB",
    },
    AutomationSpec {
        name: "inbox:synthesize",
        label: "Inbox Synthesis",
        description: "Normalize pending captures from 00_raw/inbox/ into structured wiki notes in 02_wiki/.",
        schedule_utc: "Hourly (:00 UTC)",
        schedule_wib: "Hourly (:00 WIB)",
    },
    AutomationSpec {
        name: "review:weekly",
        label: "Weekly Review",
        description: "Summarize task counts, overdue or stalled work, and 7-day note activity into the weekly periodic note.",
        schedule_utc: "Sunday 13:00 UTC",
        schedule_wib: "Sunday 20:00 WIB",
    },
    AutomationSpec {
        name: "reminder:send",
        label: "Daily Reminder",
        description: "Send due tasks, high-priority open items, and pending inbox count briefing via Telegram.",
        schedule_utc: "Daily 01:00 UTC",
        schedule_wib: "Daily 08:00 WIB",
    },
    AutomationSpec {
        name: "vault:sync",
        label: "Vault Git Sync",
        description: "Commit and sync vault changes with the configured git remote, alerting Telegram on conflicts.",
        schedule_utc: "Daily 16:00 UTC",
        schedule_wib: "Daily 23:00 WIB",
    },
];

#[laravel::input]
#[validate(authenticated)]
pub struct StoreAutomationRunInput {
    #[validate(required, max_length(100))]
    pub name: String,
}

#[derive(Serialize)]
struct AutomationRunItem {
    id: i64,
    name: String,
    trigger: AutomationTrigger,
    status: AutomationStatus,
    started_at: Timestamp,
    finished_at: Option<Timestamp>,
    summary: String,
    output: String,
}

#[derive(Serialize)]
struct InboxStats {
    pending: u64,
    synthesized: u64,
    skipped: u64,
}

#[derive(Serialize)]
struct AutomationSummary {
    name: &'static str,
    label: &'static str,
    description: &'static str,
    schedule_utc: &'static str,
    schedule_wib: &'static str,
    last_run_status: Option<AutomationStatus>,
    last_run_at: Option<Timestamp>,
}

pub async fn index() -> laravel::Result<Page> {
    let run_rows = AutomationRun::query()
        .order_by(AutomationRun::started_at.desc())
        .order_by(AutomationRun::id.desc())
        .limit(50)
        .get()
        .await?;

    let mut automations = Vec::with_capacity(AUTOMATION_SPECS.len());
    for spec in &AUTOMATION_SPECS {
        let latest = match run_rows.iter().find(|row| row.name == spec.name) {
            Some(found) => Some(found.clone()),
            None => {
                AutomationRun::query()
                    .filter(AutomationRun::name.eq(spec.name))
                    .order_by(AutomationRun::started_at.desc())
                    .order_by(AutomationRun::id.desc())
                    .first()
                    .await?
            }
        };

        automations.push(AutomationSummary {
            name: spec.name,
            label: spec.label,
            description: spec.description,
            schedule_utc: spec.schedule_utc,
            schedule_wib: spec.schedule_wib,
            last_run_status: latest.as_ref().map(|r| r.status),
            last_run_at: latest.as_ref().map(|r| r.started_at),
        });
    }

    let runs: Vec<AutomationRunItem> = run_rows
        .into_iter()
        .map(|row| AutomationRunItem {
            id: row.id,
            name: row.name,
            trigger: row.trigger,
            status: row.status,
            started_at: row.started_at,
            finished_at: row.finished_at,
            summary: row.summary,
            output: row.output,
        })
        .collect();

    let pending = InboxItem::query()
        .filter(InboxItem::status.eq(InboxItemStatus::Pending))
        .count()
        .await?;
    let synthesized = InboxItem::query()
        .filter(InboxItem::status.eq(InboxItemStatus::Synthesized))
        .count()
        .await?;
    let skipped = InboxItem::query()
        .filter(InboxItem::status.eq(InboxItemStatus::Skipped))
        .count()
        .await?;

    let inbox_stats = InboxStats {
        pending,
        synthesized,
        skipped,
    };

    Ok(inertia::render(
        "Automations/Index",
        props! {
            runs,
            inbox_stats,
            automations,
        },
    ))
}

pub async fn store(
    vault_config: Section<VaultConfig>,
    Valid(input): Valid<StoreAutomationRunInput>,
) -> laravel::Result<Redirect> {
    let name = input.name.trim();
    if !RUNNABLE_AUTOMATIONS.contains(&name) {
        invalid!(name => format!("Unsupported automation `{name}`."));
    }

    let outcome = match name {
        "vault:lint" => {
            let vault = Vault::new(&vault_config.path)?;
            vault_lint::run(&vault, AutomationTrigger::Manual).await
        }
        "inbox:synthesize" => {
            let vault = Vault::new(&vault_config.path)?;
            inbox_synthesis::run(&vault, AutomationTrigger::Manual).await
        }
        "review:weekly" => {
            let vault = Vault::new(&vault_config.path)?;
            weekly_review::run(&vault, AutomationTrigger::Manual).await
        }
        "reminder:send" => daily_reminder::run(AutomationTrigger::Manual).await,
        "vault:sync" => vault_sync::run_from_config(&vault_config, AutomationTrigger::Manual).await,
        _ => invalid!(name => format!("Unsupported automation `{name}`.")),
    };

    match outcome {
        Ok(run) => {
            inertia::flash("toast", run.summary)?;
        }
        Err(err) => {
            inertia::flash("toast", format!("Automation {name} failed: {err}"))?;
        }
    }

    Ok(redirect!(index))
}
