use laravel::queue::{Queueable, job};

use crate::actions::inbox_synthesis;
use crate::models::AutomationTrigger;

use super::{default_vault_id, run_automation_job};

#[derive(Queueable, serde::Deserialize)]
pub struct SynthesizeInbox {
    #[serde(default = "default_vault_id")]
    pub vault_id: i64,
    #[serde(default = "default_trigger")]
    pub trigger: String,
}

fn default_trigger() -> String {
    "schedule".to_string()
}

#[job(tries = 3)]
impl SynthesizeInbox {
    pub async fn handle(self) -> laravel::Result<()> {
        let trigger = AutomationTrigger::from_str_lossy(&self.trigger);
        run_automation_job(self.vault_id, trigger, "inbox:synthesize", |ctx, tr| async move {
            inbox_synthesis::run(&ctx, tr).await?;
            Ok(())
        })
        .await
    }
}
