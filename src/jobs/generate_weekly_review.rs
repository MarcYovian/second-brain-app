use laravel::queue::{Queueable, job};

use crate::actions::weekly_review;
use crate::config::VaultConfig;
use crate::models::AutomationTrigger;
use crate::vault::Vault;

#[derive(Queueable)]
pub struct GenerateWeeklyReview {
    #[serde(default = "default_trigger")]
    pub trigger: String,
}

fn default_trigger() -> String {
    "schedule".to_string()
}

#[job(tries = 3)]
impl GenerateWeeklyReview {
    pub async fn handle(self) -> laravel::Result<()> {
        let vault_path = laravel::config().section::<VaultConfig>().path.clone();
        let vault = Vault::new(&vault_path)?;
        let trigger = AutomationTrigger::from_str_lossy(&self.trigger);
        weekly_review::run(&vault, trigger).await?;
        Ok(())
    }
}
