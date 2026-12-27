use std::path::{Path, PathBuf};
use std::process::Command;

use app::actions::{
    HarvestInput, HarvestItem, daily_harvest, daily_reminder, inbox_synthesis, vault_sync, weekly_review,
};
use app::config::VaultConfig;
use app::jobs::{GenerateWeeklyReview, SynthesizeInbox};
use app::models::{AutomationRun, AutomationStatus, AutomationTrigger, InboxItem, InboxItemStatus, Note, VaultRecord};
use app::vault::{PeriodType, Vault, index_full_vault, index_single_note, periodic_note_path};
use laravel::http::{Method, client};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Dates, ToSpan};
use serde_json::json;
use tempfile::TempDir;

struct VaultGuard(PathBuf);

impl Drop for VaultGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn isolated_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let personal = root.join("personal");
    std::fs::create_dir_all(&personal).expect("create personal vault dir");
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("VAULT_PATH", personal.to_string_lossy().as_ref())
        .with_env("TELEGRAM_BOT_TOKEN", "")
        .with_env("TELEGRAM_ALLOWED_CHAT_ID", "")
        .create()
}

fn telegram_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let personal = root.join("personal");
    std::fs::create_dir_all(&personal).expect("create personal vault dir");
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("VAULT_PATH", personal.to_string_lossy().as_ref())
        .with_env("TELEGRAM_BOT_TOKEN", "test-bot-token")
        .with_env("TELEGRAM_ALLOWED_CHAT_ID", "99887766")
        .create()
}

fn test_vault() -> (Vault, VaultGuard) {
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let vault = Vault::new(&cfg.path).expect("open isolated vault");
    (vault, VaultGuard(cfg.vaults_root))
}

fn run_git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@local")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@local")
        .output()
        .expect("spawn git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[laravel::test(app = isolated_vault_app)]
async fn vault_lint_detects_all_five_issue_categories_and_records_run(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();

    // Missing frontmatter title & tags, and orphan in 02_wiki/single/
    vault.write_atomic(
        "02_wiki/single/no-fm.md",
        "Just plain body without frontmatter.\n",
        true,
    )?;

    // Folder with >= 2 notes lacking INDEX.md, plus broken link and linked note
    vault.write_atomic(
        "02_wiki/concepts/alpha.md",
        "---\ntitle: Alpha\ntags:\n  - core\n---\nLinks to [[beta]] and [[missing-target]].\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/concepts/beta.md",
        "---\ntitle: Beta\ntags: []\n---\nReferenced by alpha.\n",
        true,
    )?;

    // Folder with >= 2 notes WITH INDEX.md should NOT be flagged for missing index
    vault.write_atomic(
        "02_wiki/indexed/INDEX.md",
        "---\ntitle: Indexed\ntags:\n  - index\n---\nSee [[item]].\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/indexed/item.md",
        "---\ntitle: Item\ntags:\n  - item\n---\nBack to [[INDEX]].\n",
        true,
    )?;

    // Excluded from orphan & missing INDEX.md checks: 00_raw/*, 03_daily/*, 04_archive/*, _template.md, task_plan.md
    vault.write_atomic(
        "00_raw/inbox/raw-note.md",
        "---\ntitle: Raw\ntags:\n  - inbox\n---\nNo links here.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/raw-note-2.md",
        "---\ntitle: Raw Two\ntags:\n  - inbox\n---\nStill excluded from index check.\n",
        true,
    )?;
    vault.write_atomic(
        "03_daily/2026-12-01.md",
        "---\ntitle: Daily\ntags:\n  - daily\n---\nNo links here.\n",
        true,
    )?;
    vault.write_atomic(
        "03_daily/2026-12-02.md",
        "---\ntitle: Daily Two\ntags:\n  - daily\n---\nAlso excluded from index check.\n",
        true,
    )?;
    vault.write_atomic(
        "04_archive/old-1.md",
        "---\ntitle: Archived One\ntags:\n  - archive\n---\nNo links here.\n",
        true,
    )?;
    vault.write_atomic(
        "04_archive/old-2.md",
        "---\ntitle: Archived Two\ntags:\n  - archive\n---\nNo links here.\n",
        true,
    )?;
    vault.write_atomic(
        "task_plan.md",
        "---\ntitle: Task Plan\ntags:\n  - meta\n---\nNo links here.\n",
        true,
    )?;
    vault.write_atomic(
        "01_projects/_template.md",
        "---\ntitle: Project Template\ntags:\n  - template\n---\nNo links here.\n",
        true,
    )?;

    // Stale project (> 14 days) in canonical 01_projects/
    vault.write_atomic(
        "01_projects/old-project.md",
        "---\ntitle: Old Project\ntags:\n  - project\n---\nLinks to [[alpha]].\n",
        true,
    )?;

    let ctx = app::testing::vault_context().await?;
    index_full_vault(&ctx, false).await?;

    let old_ts = laravel::now().minus(20.days()).timestamp();
    let mut project_note = Note::query()
        .filter(Note::path.eq("01_projects/old-project.md"))
        .first()
        .await?
        .expect("project note indexed");
    update!(project_note { modified_at: old_ts }).await?;

    let mut template_note = Note::query()
        .filter(Note::path.eq("01_projects/_template.md"))
        .first()
        .await?
        .expect("template note indexed");
    update!(template_note { modified_at: old_ts }).await?;

    app.command("vault:lint --manual")
        .await
        .assert_successful()
        .assert_output_contains("frontmatter: 2")
        .assert_output_contains("missing_index: 1")
        .assert_output_contains("broken_links: 1")
        .assert_output_contains("orphans: 1")
        .assert_output_contains("stale_projects: 1");

    let run = AutomationRun::query()
        .filter(AutomationRun::name.eq("vault:lint"))
        .order_by(AutomationRun::id.desc())
        .first()
        .await?
        .expect("automation run saved");
    assert_eq!(run.trigger, AutomationTrigger::Manual);
    assert_eq!(run.status, AutomationStatus::Succeeded);
    assert!(run.finished_at.is_some());
    assert!(run.output.contains("02_wiki/single/no-fm.md"));
    assert!(run.output.contains("02_wiki/concepts/"));
    assert!(!run.output.contains("02_wiki/indexed/"));
    assert!(!run.output.contains("00_raw/inbox/"));
    assert!(!run.output.contains("03_daily/"));
    assert!(!run.output.contains("04_archive/"));
    assert!(!run.output.contains("01_projects/_template.md"));
    assert!(!run.output.contains("task_plan.md"));
    assert!(run.output.contains("missing-target"));
    assert!(run.output.contains("01_projects/old-project.md"));
    assert!(!run.output.contains("- `00_raw/inbox/raw-note.md`\n"));

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn inbox_synthesis_creates_wiki_notes_and_is_idempotent(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "00_raw/inbox/2026-12-13-rust-ownership.md",
        "---\ntitle: Rust Ownership Model\ntags:\n  - rust\n  - memory\n---\n\nOwnership prevents data races at compile time.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/2026-12-13-skip-me.md",
        "---\ntitle: Skip Me\ntags:\n  - skip\n---\n\nShould remain skipped.\n",
        true,
    )?;

    // Pre-mark second note as Skipped in inbox_items
    index_single_note(&ctx, "00_raw/inbox/2026-12-13-skip-me.md", false).await?;
    let skip_note = Note::query()
        .filter(Note::path.eq("00_raw/inbox/2026-12-13-skip-me.md"))
        .first()
        .await?
        .expect("skip note indexed");
    create!(InboxItem {
        vault_id: ctx.id(),
        note_id: skip_note.id,
        status: InboxItemStatus::Skipped,
    })
    .await?;

    let first_run = inbox_synthesis::run(&ctx, AutomationTrigger::Schedule).await?;
    assert_eq!(first_run.status, AutomationStatus::Succeeded);
    assert_eq!(first_run.trigger, AutomationTrigger::Schedule);
    assert!(first_run.summary.contains("1 synthesized, 1 skipped"));

    let wiki_content = vault.read_file("02_wiki/rust-ownership-model.md")?;
    assert!(wiki_content.contains("title: Rust Ownership Model"));
    assert!(
        wiki_content.contains("source_inbox: '[[00_raw/inbox/2026-12-13-rust-ownership.md]]'")
            || wiki_content.contains("source_inbox: \"[[00_raw/inbox/2026-12-13-rust-ownership.md]]\"")
    );
    assert!(wiki_content.contains("Ownership prevents data races at compile time."));

    let wiki_note = Note::query()
        .filter(Note::path.eq("02_wiki/rust-ownership-model.md"))
        .first()
        .await?
        .expect("synthesized wiki note indexed");
    assert_eq!(wiki_note.title, "Rust Ownership Model");

    let inbox_note = Note::query()
        .filter(Note::path.eq("00_raw/inbox/2026-12-13-rust-ownership.md"))
        .first()
        .await?
        .expect("inbox note indexed");
    let item = InboxItem::query()
        .filter(InboxItem::note_id.eq(inbox_note.id))
        .first()
        .await?
        .expect("inbox item created");
    assert_eq!(item.status, InboxItemStatus::Synthesized);
    assert_eq!(
        item.synthesized_into.as_deref(),
        Some("02_wiki/rust-ownership-model.md")
    );
    assert!(item.processed_at.is_some());

    // Second run via queued job must be idempotent
    SynthesizeInbox {
        vault_id: ctx.id(),
        trigger: "manual".to_string(),
    }
    .dispatch()
    .await?;

    let second_run = AutomationRun::query()
        .filter(AutomationRun::name.eq("inbox:synthesize"))
        .order_by(AutomationRun::id.desc())
        .first()
        .await?
        .expect("second run recorded");
    assert_eq!(second_run.trigger, AutomationTrigger::Manual);
    assert!(second_run.summary.contains("0 synthesized, 2 skipped"));
    assert!(vault.read_file("02_wiki/rust-ownership-model-2.md").is_err());

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn weekly_review_writes_and_updates_weekly_periodic_note(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;
    let yesterday = laravel::now().minus(1.days()).date();

    vault.write_atomic(
        "04_projects/roadmap.md",
        &format!(
            "---\ntitle: Q4 Roadmap\ntags:\n  - project\n---\n\n- [ ] Overdue milestone [high] due: {yesterday}\n- [/] Ongoing refactor [medium]\n- [x] Initial setup [low]\n"
        ),
        true,
    )?;
    index_full_vault(&ctx, false).await?;

    let run = weekly_review::run(&ctx, AutomationTrigger::Schedule).await?;
    assert_eq!(run.status, AutomationStatus::Succeeded);

    let weekly_path = periodic_note_path(PeriodType::Weekly, laravel::now().date());
    let weekly_content = vault.read_file(weekly_path.as_str())?;
    assert!(weekly_content.contains("## Weekly Review"));
    assert!(weekly_content.contains("- Todo: 1"));
    assert!(weekly_content.contains("- In Progress: 1"));
    assert!(weekly_content.contains("- Done: 1"));
    assert!(weekly_content.contains("Overdue milestone"));
    assert!(weekly_content.contains("Ongoing refactor"));
    assert!(weekly_content.contains("04_projects/roadmap.md"));

    // Preserve user section when updating existing weekly periodic note
    let with_user_notes = format!("{weekly_content}\n## Personal Reflections\n\nKeep shipping.\n");
    vault.write_atomic(weekly_path.as_str(), &with_user_notes, true)?;

    let second_run = weekly_review::run(&ctx, AutomationTrigger::Manual).await?;
    assert_eq!(second_run.status, AutomationStatus::Succeeded);
    let updated_weekly = vault.read_file(weekly_path.as_str())?;
    assert!(updated_weekly.contains("## Personal Reflections"));
    assert!(updated_weekly.contains("Keep shipping."));

    let indexed_weekly = Note::query()
        .filter(Note::path.eq(weekly_path.as_str()))
        .first()
        .await?;
    assert!(indexed_weekly.is_some());

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn daily_reminder_skips_cleanly_when_telegram_creds_missing(_app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;
    let sent = daily_reminder::send_telegram_message("Hello").await?;
    assert!(!sent);

    let run = daily_reminder::run(&ctx, AutomationTrigger::Schedule).await?;
    assert_eq!(run.name, "reminder:send");
    assert_eq!(run.status, AutomationStatus::Succeeded);
    assert!(run.summary.contains("Skipped"));

    Ok(())
}

#[laravel::test(app = telegram_vault_app)]
async fn daily_reminder_sends_telegram_briefing_with_fake_http(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let today = laravel::now().date();

    vault.write_atomic(
        "04_projects/sprint.md",
        &format!("---\ntitle: Sprint Tasks\ntags:\n  - sprint\n---\n\n- [ ] Ship Fase 5 [high] due: {today}\n"),
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/idea.md",
        "---\ntitle: New Idea\ntags:\n  - inbox\n---\nCapture something.\n",
        true,
    )?;
    let ctx = app::testing::vault_context().await?;
    index_full_vault(&ctx, false).await?;

    let http = client::fake()
        .with(
            "api.telegram.org/*",
            json!({ "ok": true, "result": { "message_id": 1 } }),
        )
        .prevent_stray_requests();

    app.command("reminder:send --manual")
        .await
        .assert_successful()
        .assert_output_contains("Daily reminder sent via Telegram");

    http.assert_sent_count(1);
    http.assert_sent(|req| {
        req.method() == Method::POST
            && req.url() == "https://api.telegram.org/bottest-bot-token/sendMessage"
            && req.data()["chat_id"] == "99887766"
            && req.data()["text"]
                .as_str()
                .is_some_and(|t| t.contains("Ship Fase 5") && t.contains("Pending Inbox Notes: 1"))
    });

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn daily_harvest_merges_and_deduplicates_idempotently(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    let payload: HarvestInput = serde_json::from_value(json!({
        "date": "2026-12-10",
        "items": [
            { "source": "git", "text": "Implemented Fase 5", "ref": "abc123" },
            { "source": "git", "text": "Implemented Fase 5", "ref": "abc123" },
            { "source": "claude", "text": "Reviewed PR #42" }
        ]
    }))?;

    let first = daily_harvest::run(&ctx, payload.clone()).await?;
    assert_eq!(first.path, "03_daily/2026-12-10.md");
    assert_eq!(first.added_count, 2);
    assert_eq!(first.skipped_duplicates, 1);
    assert_eq!(first.total_items, 2);

    // Repeat with identical items + 1 new item
    let second_input = HarvestInput {
        date: Some("2026-12-10".to_string()),
        items: vec![
            payload.items[0].clone(),
            payload.items[2].clone(),
            HarvestItem {
                source: "codex".to_string(),
                text: "Added integration tests".to_string(),
                reference: Some("tests/automations.rs".to_string()),
            },
        ],
    };

    let second = daily_harvest::run(&ctx, second_input).await?;
    assert_eq!(second.added_count, 1);
    assert_eq!(second.skipped_duplicates, 2);
    assert_eq!(second.total_items, 3);

    let content = vault.read_file("03_daily/2026-12-10.md")?;
    assert!(content.contains("## Harvested Activity"));
    assert_eq!(content.matches("Implemented Fase 5").count(), 1);
    assert_eq!(content.matches("Reviewed PR #42").count(), 1);
    assert_eq!(content.matches("Added integration tests").count(), 1);

    let indexed = Note::query()
        .filter(Note::path.eq("03_daily/2026-12-10.md"))
        .first()
        .await?;
    assert!(indexed.is_some());

    // Invalid date must fail cleanly
    let bad = daily_harvest::run(
        &ctx,
        HarvestInput {
            date: Some("../etc/passwd".to_string()),
            items: vec![],
        },
    )
    .await;
    assert!(bad.is_err());

    Ok(())
}

#[laravel::test(app = telegram_vault_app)]
async fn vault_sync_records_success_and_alerts_telegram_on_git_failure(_app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    // 1. Failure on non-git vault records Failed run and sends Telegram alert
    let http = client::fake()
        .with("api.telegram.org/*", json!({ "ok": true }))
        .prevent_stray_requests();

    let failed = vault_sync::run(&ctx, AutomationTrigger::Schedule).await;
    assert!(failed.is_err());

    let failed_run = AutomationRun::query()
        .filter(AutomationRun::name.eq("vault:sync"))
        .order_by(AutomationRun::id.desc())
        .first()
        .await?
        .expect("failed sync recorded");
    assert_eq!(failed_run.status, AutomationStatus::Failed);
    assert!(failed_run.finished_at.is_some());
    http.assert_sent_count(1);

    // 2. Success on real git repository with bare remote
    let remote_dir = TempDir::new().expect("create bare remote");
    run_git(remote_dir.path(), &["init", "--bare"]);

    let vaults_root = laravel::config().section::<VaultConfig>().vaults_root.clone();
    let local_dir = vaults_root.join("git-vault");
    std::fs::create_dir_all(&local_dir)?;
    run_git(&local_dir, &["clone", remote_dir.path().to_str().unwrap(), "."]);
    std::fs::write(local_dir.join("README.md"), "# Vault\n")?;
    run_git(&local_dir, &["add", "."]);
    run_git(&local_dir, &["commit", "-m", "initial"]);
    run_git(&local_dir, &["push", "-u", "origin", "HEAD"]);

    let default_rec = VaultRecord::find_by_slug("personal").await?.expect("default vault");
    let git_record = create!(VaultRecord {
        user_id: default_rec.user_id,
        slug: "git-vault",
        name: "Git Vault",
        root_path: "git-vault",
        kind: "personal",
        is_default: false,
        notify_telegram: false,
        settings: json!({
            "git_author_name": "Test Bot",
            "git_author_email": "test@local",
            "git_committer_name": "Test Bot",
            "git_committer_email": "test@local",
        }),
    })
    .await?;
    let git_ctx = app::testing::vault_context_for(&git_record)?;
    git_ctx
        .fs()
        .write_atomic("02_wiki/sync-test.md", "# Sync Test\n", true)?;

    let ok_run = vault_sync::run(&git_ctx, AutomationTrigger::Manual).await?;
    assert_eq!(ok_run.status, AutomationStatus::Succeeded);
    assert_eq!(ok_run.trigger, AutomationTrigger::Manual);
    assert!(ok_run.summary.contains("committed local changes and pushed to remote"));

    let log = run_git(remote_dir.path(), &["log", "-1", "--pretty=%s"]);
    assert!(log.contains("vault: sync"));

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn inbox_synthesis_skips_readme_and_underscore_templates(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "00_raw/inbox/README.md",
        "---\ntitle: Inbox Guide\ntags:\n  - docs\n---\n\nUsage instructions.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/readme.md",
        "---\ntitle: Lowercase Readme\ntags:\n  - docs\n---\n\nMore instructions.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/_template.md",
        "---\ntitle: Inbox Template\ntags:\n  - template\n---\n\nTemplate body.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/2026-12-13-valid-note.md",
        "---\ntitle: Valid Inbox Note\ntags:\n  - idea\n---\n\nActual captured thought.\n",
        true,
    )?;

    let run = inbox_synthesis::run(&ctx, AutomationTrigger::Schedule).await?;
    assert_eq!(run.status, AutomationStatus::Succeeded);
    assert!(run.summary.contains("1 synthesized, 0 skipped"));

    assert!(vault.read_file("02_wiki/valid-inbox-note.md").is_ok());
    assert!(vault.read_file("02_wiki/inbox-guide.md").is_err());
    assert!(vault.read_file("02_wiki/lowercase-readme.md").is_err());
    assert!(vault.read_file("02_wiki/inbox-template.md").is_err());
    assert!(vault.read_file("02_wiki/readme.md").is_err());
    assert!(vault.read_file("02_wiki/template.md").is_err());

    for excluded_path in [
        "00_raw/inbox/README.md",
        "00_raw/inbox/readme.md",
        "00_raw/inbox/_template.md",
    ] {
        let note = Note::query()
            .filter(Note::path.eq(excluded_path))
            .first()
            .await?
            .expect("excluded inbox file should remain indexed as a normal note");
        let item = InboxItem::query()
            .filter(InboxItem::note_id.eq(note.id))
            .first()
            .await?;
        assert!(
            item.is_none(),
            "excluded file {excluded_path} must not create an InboxItem row"
        );
    }

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn scheduled_jobs_execute_cleanly_via_handle(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();

    vault.write_atomic(
        "00_raw/inbox/2026-12-13-job-note.md",
        "---\ntitle: Job Note\ntags:\n  - queue\n---\n\nSynthesized via job handle.\n",
        true,
    )?;
    vault.write_atomic(
        "04_projects/job-review.md",
        "---\ntitle: Job Review Project\ntags:\n  - project\n---\n\n- [ ] Verify queue worker [high]\n",
        true,
    )?;
    let ctx = app::testing::vault_context().await?;
    index_full_vault(&ctx, false).await?;

    SynthesizeInbox {
        vault_id: ctx.id(),
        trigger: "schedule".to_string(),
    }
    .handle()
    .await?;

    let synth_run = AutomationRun::query()
        .filter(AutomationRun::name.eq("inbox:synthesize"))
        .order_by(AutomationRun::id.desc())
        .first()
        .await?
        .expect("inbox:synthesize run recorded");
    assert_eq!(synth_run.trigger, AutomationTrigger::Schedule);
    assert_eq!(synth_run.status, AutomationStatus::Succeeded);
    assert!(vault.read_file("02_wiki/job-note.md").is_ok());

    GenerateWeeklyReview {
        vault_id: ctx.id(),
        trigger: "schedule".to_string(),
    }
    .handle()
    .await?;

    let review_run = AutomationRun::query()
        .filter(AutomationRun::name.eq("review:weekly"))
        .order_by(AutomationRun::id.desc())
        .first()
        .await?
        .expect("review:weekly run recorded");
    assert_eq!(review_run.trigger, AutomationTrigger::Schedule);
    assert_eq!(review_run.status, AutomationStatus::Succeeded);

    let weekly_path = periodic_note_path(PeriodType::Weekly, laravel::now().date());
    let weekly_content = vault.read_file(weekly_path.as_str())?;
    assert!(weekly_content.contains("## Weekly Review"));
    assert!(weekly_content.contains("- Todo: 1"));

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn inbox_synthesis_skips_opted_out_ephemeral_and_episodic_notes(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "00_raw/inbox/normal-note.md",
        "---\ntitle: Normal Wiki Candidate\ntags: [idea]\n---\nShould synthesize.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/opt-out.md",
        "---\ntitle: Opt Out Scratchpad\nauto_synthesize: false\ntags: [debug]\n---\nMust stay out of wiki.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/ephemeral-log.md",
        "---\ntitle: Ephemeral Log\nstatus: ephemeral\ntags: [debug]\n---\nTemporary debug log.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/inbox/lesson-log.md",
        "---\ntitle: Lesson Log\nkind: lesson\ntags: [lesson]\n---\nNegative knowledge.\n",
        true,
    )?;

    let run = inbox_synthesis::run(&ctx, AutomationTrigger::Manual).await?;
    assert_eq!(run.status, AutomationStatus::Succeeded);
    assert!(vault.read_file("02_wiki/normal-wiki-candidate.md").is_ok());
    assert!(vault.read_file("02_wiki/opt-out-scratchpad.md").is_err());
    assert!(vault.read_file("02_wiki/ephemeral-log.md").is_err());
    assert!(vault.read_file("02_wiki/lesson-log.md").is_err());

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn vault_lint_detects_expired_and_superseded_active_notes(_app: Application) -> laravel::Result<()> {
    use app::actions::vault_lint;

    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    vault.write_atomic(
        "00_raw/handoffs/2020-01-01-old-handoff.md",
        "---\ntitle: Old Handoff\ntags: [handoff]\nexpires_at: \"2020-01-01\"\n---\nExpired.\n",
        true,
    )?;
    vault.write_atomic(
        "00_raw/handoffs/bad-date.md",
        "---\ntitle: Bad Date\ntags: [handoff]\nexpires_at: \"not-a-date\"\n---\nShould not crash lint.\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/old-decision.md",
        "---\ntitle: Old Decision\ntags: [adr]\nstatus: superseded\n---\nReplaced by v2.\n",
        true,
    )?;
    vault.write_atomic(
        "04_archive/archived-superseded.md",
        "---\ntitle: Archived Superseded\ntags: [adr]\nstatus: superseded\nexpires_at: \"2020-01-01\"\n---\nAlready archived.\n",
        true,
    )?;

    index_full_vault(&ctx, false).await?;
    let report = vault_lint::inspect(&ctx).await?;

    assert!(
        report
            .expired_notes
            .iter()
            .any(|(path, date)| path == "00_raw/handoffs/2020-01-01-old-handoff.md" && date == "2020-01-01")
    );
    assert!(
        !report
            .expired_notes
            .iter()
            .any(|(path, _)| path == "04_archive/archived-superseded.md")
    );
    assert!(
        report
            .superseded_active_notes
            .contains(&"02_wiki/old-decision.md".to_string())
    );
    assert!(
        !report
            .superseded_active_notes
            .contains(&"04_archive/archived-superseded.md".to_string())
    );

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn audit_summary_and_prune_respect_window_and_empty_state(_app: Application) -> laravel::Result<()> {
    use app::actions::audit_summary::{prune_audit_logs, summarize};
    use app::models::McpAuditLog;

    let (_vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;

    // Empty state: 0 calls, 0.0 error rate.
    let empty = summarize(&ctx, 30).await?;
    assert_eq!(empty.total_calls, 0);
    assert_eq!(empty.error_count, 0);
    assert_eq!(empty.error_rate, 0.0);

    // Recent ok + recent error + aged (>40 days) log.
    create!(McpAuditLog {
        vault_id: ctx.id(),
        api_token_id: None,
        tool: "hybrid_search",
        path_hash: None,
        ok: true,
        error_code: None,
    })
    .await?;
    create!(McpAuditLog {
        vault_id: ctx.id(),
        api_token_id: None,
        tool: "put_content",
        path_hash: None,
        ok: false,
        error_code: Some("tool_error"),
    })
    .await?;
    let mut old_row = create!(McpAuditLog {
        vault_id: ctx.id(),
        api_token_id: None,
        tool: "legacy_tool",
        path_hash: None,
        ok: true,
        error_code: None,
    })
    .await?;
    let aged_ts = laravel::now().minus(45.days()).timestamp();
    update!(old_row { created_at: aged_ts }).await?;

    let summary = summarize(&ctx, 30).await?;
    assert_eq!(summary.total_calls, 2);
    assert_eq!(summary.error_count, 1);
    assert_eq!(summary.error_rate, 50.0);

    let deleted = prune_audit_logs(30).await?;
    assert_eq!(deleted, 1);

    let remaining = McpAuditLog::query()
        .filter(McpAuditLog::vault_id.eq(ctx.id()))
        .count()
        .await?;
    assert_eq!(remaining, 2);

    Ok(())
}
