mod inspire;
mod vault_index;
mod vault_search;
mod vault_watch;

use laravel::schedule::{self, Schedule};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
}
