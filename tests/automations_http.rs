use std::path::PathBuf;

use app::config::VaultConfig;
use app::models::{ApiToken, ApiTokenVault, AutomationRun, AutomationStatus, AutomationTrigger, User};
use app::vault::{Vault, index_full_vault};
use laravel::model::create;
use laravel::testing::prelude::*;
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

fn test_vault() -> (Vault, VaultGuard) {
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let vault = Vault::new(&cfg.path).expect("open isolated vault");
    (vault, VaultGuard(cfg.vaults_root))
}

#[laravel::test(app = isolated_vault_app)]
async fn daily_harvest_api_enforces_harvest_ability_and_deduplicates(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let ctx = app::testing::vault_context().await?;

    let (capture_plain, capture_hash) = ApiToken::generate_token();
    let capture_token = create!(ApiToken {
        user_id: user.id,
        name: "capture-only",
        token_hash: &capture_hash,
        abilities: json!(["capture"]),
    })
    .await?;
    ApiTokenVault::grant(capture_token.id, ctx.id(), None).await?;

    let (harvest_plain, harvest_hash) = ApiToken::generate_token();
    let harvest_token = create!(ApiToken {
        user_id: user.id,
        name: "harvest-agent",
        token_hash: &harvest_hash,
        abilities: json!(["harvest"]),
    })
    .await?;
    ApiTokenVault::grant(harvest_token.id, ctx.id(), None).await?;

    let payload = json!({
        "date": "2026-12-13",
        "items": [
            { "source": "github", "text": "Merged PR #42", "ref": "org/repo#42" },
            { "source": "calendar", "text": "Architecture sync" }
        ]
    });

    // Unauthenticated -> 401
    app.post("/api/v1/daily-harvests")
        .json(payload.clone())
        .await
        .assert_unauthorized();

    // Capture-only token -> 403
    app.post("/api/v1/daily-harvests")
        .header("Authorization", format!("Bearer {capture_plain}"))
        .json(payload.clone())
        .await
        .assert_forbidden();

    // Empty items -> 422 validation error
    app.post("/api/v1/daily-harvests")
        .header("Authorization", format!("Bearer {harvest_plain}"))
        .json(json!({ "date": "2026-12-13", "items": [] }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["items"]);

    // Invalid date -> 422 validation error
    app.post("/api/v1/daily-harvests")
        .header("Authorization", format!("Bearer {harvest_plain}"))
        .json(json!({
            "date": "not-a-date",
            "items": [{ "source": "github", "text": "Check" }]
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["date"]);

    // Valid harvest token -> 201 Created
    let first = app
        .post("/api/v1/daily-harvests")
        .header("Authorization", format!("Bearer {harvest_plain}"))
        .json(payload.clone())
        .await;
    first.assert_created();
    let first_json = first.json();
    assert_eq!(first_json["data"]["path"], "03_daily/2026-12-13.md");
    assert_eq!(first_json["data"]["added_count"], 2);
    assert_eq!(first_json["data"]["skipped_duplicates"], 0);
    assert_eq!(first_json["data"]["total_items"], 2);

    let daily_raw = vault.read_file("03_daily/2026-12-13.md")?;
    assert!(daily_raw.contains("## Harvested Activity"));
    assert!(daily_raw.contains("[github] Merged PR #42 (org/repo#42)"));
    assert!(daily_raw.contains("[calendar] Architecture sync"));

    // Repeated POST with identical items -> 201 Created, 0 added, 2 skipped
    let second = app
        .post("/api/v1/daily-harvests")
        .header("Authorization", format!("Bearer {harvest_plain}"))
        .json(payload)
        .await;
    second.assert_created();
    let second_json = second.json();
    assert_eq!(second_json["data"]["added_count"], 0);
    assert_eq!(second_json["data"]["skipped_duplicates"], 2);
    assert_eq!(second_json["data"]["total_items"], 2);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn automations_page_requires_auth_and_renders_inertia_props(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    vault.write_atomic(
        "00_raw/inbox/2026-12-13-idea.md",
        "---\ntitle: Idea\ntags:\n  - inbox\n---\n\nQuick inbox idea.\n",
        true,
    )?;
    let ctx = app::testing::vault_context().await?;
    index_full_vault(&ctx, true).await?;

    // Unauthenticated GET -> 302 redirect to /login
    app.get("/automations").await.assert_redirect_to("/login");
    app.get("/v/personal/automations").await.assert_redirect_to("/login");

    // Unauthenticated POST -> 302 redirect to /login
    app.post("/v/personal/automations")
        .form([("name", "vault:lint")])
        .await
        .assert_redirect_to("/login");

    // Legacy GET /automations redirects to /v/personal/automations
    app.get("/automations")
        .acting_as(&user)
        .await
        .assert_redirect_to("/v/personal/automations");

    app.get("/v/personal/automations")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Automations/Index")
        .has("runs")
        .has("inbox_stats")
        .equals("inbox_stats.pending", 0)
        .equals("inbox_stats.synthesized", 0)
        .equals("inbox_stats.skipped", 0)
        .has_count("automations", 5);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn automations_manual_trigger_runs_actions_and_rejects_unknown_names(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    vault.write_atomic(
        "00_raw/inbox/2026-12-13-capture.md",
        "---\ntitle: Capture Topic\ntags:\n  - inbox\n---\n\nBody for synthesis.\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/overview.md",
        "---\ntitle: Overview\ntags:\n  - wiki\n---\n\nSee [[missing-target]].\n- [ ] Write docs [high]\n",
        true,
    )?;
    let ctx = app::testing::vault_context().await?;
    index_full_vault(&ctx, true).await?;

    // Unknown automation name rejected cleanly via JSON (422) and form (redirect back with errors)
    app.post("/v/personal/automations")
        .acting_as(&user)
        .from("/v/personal/automations")
        .json(json!({ "name": "unknown:job" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["name"]);

    app.post("/v/personal/automations")
        .acting_as(&user)
        .from("/v/personal/automations")
        .form([("name", "unknown:job")])
        .await
        .assert_redirect_back_with_errors(&["name"]);

    // Manual trigger for vault:lint, inbox:synthesize, review:weekly
    for automation_name in ["vault:lint", "inbox:synthesize", "review:weekly"] {
        let res = app
            .post("/v/personal/automations")
            .acting_as(&user)
            .from("/v/personal/automations")
            .form([("name", automation_name)])
            .follow_redirects()
            .await;

        res.assert_ok()
            .assert_inertia()
            .component("Automations/Index")
            .has_flash("toast");

        let run = AutomationRun::query()
            .filter(AutomationRun::name.eq(automation_name))
            .order_by(AutomationRun::id.desc())
            .first()
            .await?
            .expect("manual automation run inserted");

        assert_eq!(run.trigger, AutomationTrigger::Manual);
        assert_eq!(run.status, AutomationStatus::Succeeded);
    }

    // Verify inbox synthesis updated inbox_stats on Automations/Index
    app.get("/v/personal/automations")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Automations/Index")
        .equals("inbox_stats.synthesized", 1)
        .has_count("runs", 3);

    Ok(())
}
