mod inspire;
mod token_create;
mod user_create;
mod vault_index;
mod vault_search;
mod vault_watch;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
}
