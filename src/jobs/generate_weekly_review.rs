use laravel::queue::{Queueable, job};

use crate::actions::weekly_review;
use crate::models::AutomationTrigger;

use super::{default_vault_id, run_automation_job};

#[derive(Queueable, serde::Deserialize)]
pub struct GenerateWeeklyReview {
    #[serde(default = "default_vault_id")]
    pub vault_id: i64,
    #[serde(default = "default_trigger")]
    pub trigger: String,
}

fn default_trigger() -> String {
    "schedule".to_string()
}

#[job(tries = 3)]
impl GenerateWeeklyReview {
    pub async fn handle(self) -> laravel::Result<()> {
        let trigger = AutomationTrigger::from_str_lossy(&self.trigger);
        run_automation_job(self.vault_id, trigger, "review:weekly", |ctx, tr| async move {
            weekly_review::run(&ctx, tr).await?;
            Ok(())
        })
        .await
    }
}
