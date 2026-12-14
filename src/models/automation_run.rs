use std::future::Future;

use laravel::model::{create, model, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AutomationTrigger {
    Schedule,
    Manual,
}

impl AutomationTrigger {
    pub fn from_str_lossy(raw: &str) -> Self {
        if raw.trim().eq_ignore_ascii_case("manual") {
            Self::Manual
        } else {
            Self::Schedule
        }
    }

    pub fn from_manual_flag(manual: bool) -> Self {
        if manual { Self::Manual } else { Self::Schedule }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum AutomationStatus {
    Running,
    Succeeded,
    Failed,
}

#[model(table = "automation_runs")]
pub struct AutomationRun {
    pub id: i64,
    pub vault_id: Option<i64>,
    pub name: String,
    pub trigger: AutomationTrigger,
    pub status: AutomationStatus,
    pub started_at: Timestamp,
    pub finished_at: Option<Timestamp>,
    #[default]
    pub summary: String,
    #[default]
    pub output: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Record an automation run lifecycle around an async operation returning `(summary, output)`.
pub async fn record_run<F, Fut>(
    vault_id: Option<i64>,
    name: &str,
    trigger: AutomationTrigger,
    f: F,
) -> laravel::Result<AutomationRun>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = laravel::Result<(String, String)>>,
{
    let started_at = laravel::now().timestamp();
    let mut run = create!(AutomationRun {
        vault_id,
        name,
        trigger,
        status: AutomationStatus::Running,
        started_at,
    })
    .await?;

    match f().await {
        Ok((summary, output)) => {
            let finished_at = laravel::now().timestamp();
            update!(run {
                status: AutomationStatus::Succeeded,
                finished_at: Some(finished_at),
                summary: &summary,
                output: &output,
            })
            .await?;
            Ok(run)
        }
        Err(err) => {
            let finished_at = laravel::now().timestamp();
            let message = err.to_string();
            let _ = update!(run {
                status: AutomationStatus::Failed,
                finished_at: Some(finished_at),
                summary: &message,
                output: &message,
            })
            .await;
            Err(err)
        }
    }
}
