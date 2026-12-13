mod inbox_synthesize;
mod inspire;
mod reminder_send;
mod review_weekly;
mod token_create;
mod user_create;
mod vault_index;
mod vault_lint;
mod vault_search;
mod vault_sync;
mod vault_watch;

use laravel::schedule::{self, Schedule, Weekday};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.use_cache("database");

    schedule
        .command("reminder:send")
        .daily_at("01:00")
        .without_overlapping();
    schedule.command("vault:sync").daily_at("16:00").without_overlapping();
    schedule.command("vault:lint").daily_at("20:00").without_overlapping();
    schedule.command("inbox:synthesize").hourly().without_overlapping();
    schedule
        .command("review:weekly")
        .weekly_on(Weekday::Sunday, "13:00")
        .without_overlapping();
}
