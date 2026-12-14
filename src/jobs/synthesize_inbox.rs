use laravel::queue::{Queueable, job};

use crate::actions::inbox_synthesis;
use crate::config::VaultConfig;
use crate::models::AutomationTrigger;
use crate::vault::VaultContext;

#[derive(Queueable)]
pub struct SynthesizeInbox {
    #[serde(default = "default_trigger")]
    pub trigger: String,
}

fn default_trigger() -> String {
    "schedule".to_string()
}

#[job(tries = 3)]
impl SynthesizeInbox {
    pub async fn handle(self) -> laravel::Result<()> {
        let vault_config = laravel::config().section::<VaultConfig>().clone();
        let ctx = VaultContext::resolve_default_legacy(&vault_config).await?;
        let trigger = AutomationTrigger::from_str_lossy(&self.trigger);
        inbox_synthesis::run(&ctx, trigger).await?;
        Ok(())
    }
}
