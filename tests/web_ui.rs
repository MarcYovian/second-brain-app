use std::path::PathBuf;

use app::config::VaultConfig;
use app::jobs::RebuildIndex;
use app::models::{ApiToken, Note, NoteTask, TaskStatus, User, VaultRecord};
use app::vault::{Vault, index_full_vault};
use laravel::model::create;
use laravel::queue;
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
        .create()
}

fn test_vault() -> (Vault, VaultGuard) {
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let vault = Vault::new(&cfg.path).expect("open isolated vault");
    (vault, VaultGuard(cfg.vaults_root))
}

async fn seed_sample_vault(vault: &Vault) -> laravel::Result<()> {
    vault.write_atomic(
        "00_raw/inbox/2026-12-13-capture.md",
        "---\ntitle: Quick Capture\ntags:\n  - inbox\n  - rust\n---\n\nCaptured idea referencing [[rust-notes]].\n- [ ] Triage capture [high] due: 2026-12-20\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/rust-notes.md",
        "---\ntitle: Rust Notes\ntags:\n  - rust\n---\n\nOwnership and borrowing.\nSee [[missing-target]].\n- [/] Review lifetimes [medium]\n- [x] Setup toolchain [low]\n",
        true,
    )?;
    let ctx = app::testing::vault_context().await?;
    index_full_vault(&ctx, true).await?;
    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn unauthenticated_web_routes_redirect_to_login(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();

    for path in [
        "/",
        "/vaults",
        "/vaults/create",
        "/v/personal/dashboard",
        "/v/personal/notes",
        "/v/personal/notes/create",
        "/v/personal/graph",
        "/v/personal/tasks",
        "/v/personal/integrations",
        "/api-tokens",
    ] {
        app.get(path).await.assert_redirect_to("/login");
    }

    app.get("/v/personal/search?q=rust").await.assert_redirect_to("/login");
    app.post("/v/personal/notes")
        .json(json!({ "path": "02_wiki/x.md", "content": "hi" }))
        .await
        .assert_unauthorized();

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn authenticated_user_visiting_login_redirects_home_and_shared_props_exclude_secrets(
    app: Application,
) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let user = User::factory().create().await?;

    app.get("/login").acting_as(&user).await.assert_redirect_to("/");

    // User with no active vaults redirects from `/` to `/vaults`
    app.get("/").acting_as(&user).await.assert_redirect_to("/vaults");

    // Once a vault exists, `/` redirects to `/v/{default_slug}/dashboard` and shares `vaults` + `currentVault`
    let _ctx = app::testing::vault_context().await?;
    app.get("/")
        .acting_as(&user)
        .await
        .assert_redirect_to("/v/personal/dashboard");

    app.get("/v/personal/dashboard")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Dashboard/Show")
        .has("name")
        .equals("auth.user.id", user.id)
        .equals("auth.user.name", user.name.clone())
        .equals("auth.user.email", user.email.clone())
        .has_count("vaults", 1)
        .equals("currentVault.slug", "personal")
        .missing("auth.user.password")
        .missing("auth.user.remember_token");

    // Global `/vaults` has `vaults` shared prop and `currentVault: null`
    app.get("/vaults")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Vaults/Index")
        .has_count("vaults", 1)
        .equals("currentVault", json!(null));

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn dashboard_and_graph_and_integrations_render_expected_props(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    seed_sample_vault(&vault).await?;

    // Legacy GET redirects preserve query strings
    app.get("/notes?folder=02_wiki&tag=rust")
        .acting_as(&user)
        .await
        .assert_redirect_to("/v/personal/notes?folder=02_wiki&tag=rust");
    app.get("/graph")
        .acting_as(&user)
        .await
        .assert_redirect_to("/v/personal/graph");

    app.get("/v/personal/dashboard")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Dashboard/Show")
        .equals("stats.total_notes", 2)
        .equals("stats.total_links", 2)
        .equals("stats.broken_links", 1)
        .equals("stats.tasks_todo", 1)
        .equals("stats.tasks_in_progress", 1)
        .equals("stats.tasks_done", 1)
        .equals("stats.inbox_count", 1)
        .has_count("recent_notes", 2)
        .has_count("upcoming_tasks", 2)
        .has_count("folders", 2);

    app.get("/v/personal/graph")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Graph/Show")
        .has_count("nodes", 2)
        .has_count("edges", 1)
        .equals("broken_links_count", 1)
        .has_count("folders", 2);

    app.get("/v/personal/integrations")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Integrations/Index")
        .has("app_url")
        .has("mcp_endpoint")
        .has("capture_endpoint")
        .has("web_clip_endpoint")
        .has("daily_harvest_endpoint")
        .has("telegram_webhook_endpoint")
        .has("tools");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn notes_crud_validation_and_filtering_work_end_to_end(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    seed_sample_vault(&vault).await?;

    // Index + filter by folder/tag/q
    app.get("/v/personal/notes?folder=02_wiki&tag=rust&q=Ownership")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Notes/Index")
        .has("notes")
        .has_count("all_notes_tree", 2)
        .has("folders")
        .has("tags");

    // Create page
    app.get("/v/personal/notes/create?folder=02_wiki")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Notes/Create")
        .equals("default_folder", "02_wiki")
        .has("folders");

    // Path traversal rejected as validation error
    app.post("/v/personal/notes")
        .acting_as(&user)
        .from("/v/personal/notes/create")
        .form([("path", "../escape.md"), ("title", "Bad"), ("content", "nope")])
        .await
        .assert_redirect_back_with_errors(&["path"]);

    // Duplicate path rejected as validation error
    app.post("/v/personal/notes")
        .acting_as(&user)
        .from("/v/personal/notes/create")
        .form([("path", "02_wiki/rust-notes"), ("title", "Dup"), ("content", "dup")])
        .await
        .assert_redirect_back_with_errors(&["path"]);

    // Store valid note (auto-adds .md, indexes synchronously, flashes toast, redirects to /v/personal/notes/{id})
    let created = app
        .post("/v/personal/notes")
        .acting_as(&user)
        .form([
            ("path", "02_wiki/new-topic"),
            ("title", "New Topic"),
            ("content", "Links to [[rust-notes]].\n- [ ] Check note"),
        ])
        .follow_redirects()
        .await;

    let new_note = Note::query()
        .filter(Note::path.eq("02_wiki/new-topic.md"))
        .first()
        .await?
        .expect("new note indexed synchronously");

    created
        .assert_ok()
        .assert_inertia()
        .component("Notes/Show")
        .equals("note.id", new_note.id)
        .equals("note.title", "New Topic")
        .equals("missing_on_disk", false)
        .has_count("outlinks", 1)
        .has_count("tasks", 1)
        .has_flash("toast");

    // Edit page
    app.get(format!("/v/personal/notes/{}/edit", new_note.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Notes/Edit")
        .equals("note.id", new_note.id)
        .has("content");

    // Update note
    let updated = app
        .put(format!("/v/personal/notes/{}", new_note.id))
        .acting_as(&user)
        .form([(
            "content",
            "---\ntitle: Updated Topic\n---\n\nRevised body with #updated.\n",
        )])
        .follow_redirects()
        .await;

    updated
        .assert_ok()
        .assert_inertia()
        .component("Notes/Show")
        .equals("note.title", "Updated Topic")
        .has_flash("toast");

    assert!(vault.read_file("02_wiki/new-topic.md")?.contains("Revised body"));

    // Delete note (moves to trash on disk and removes DB row)
    let deleted = app
        .delete(format!("/v/personal/notes/{}", new_note.id))
        .acting_as(&user)
        .follow_redirects()
        .await;

    deleted
        .assert_ok()
        .assert_inertia()
        .component("Notes/Index")
        .has_flash("toast");

    assert!(
        Note::find(new_note.id).await?.is_none(),
        "deleted note should be removed from DB"
    );
    assert!(
        vault.read_file("02_wiki/new-topic.md").is_err(),
        "deleted note should no longer exist at original path"
    );

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn tasks_index_and_toggle_and_search_work(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    seed_sample_vault(&vault).await?;

    app.get("/v/personal/tasks?priority=high")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Tasks/Index")
        .has_count("tasks", 1)
        .equals("filters.priority", "high");

    let task = NoteTask::query()
        .filter(NoteTask::status.eq(TaskStatus::Todo))
        .first()
        .await?
        .expect("todo task exists");

    let toggled = app
        .put(format!("/v/personal/tasks/{}", task.id))
        .acting_as(&user)
        .from("/v/personal/tasks")
        .form([("status", "done")])
        .await;
    toggled.assert_redirect_to("/v/personal/tasks");

    let refreshed_task = NoteTask::query()
        .filter(NoteTask::note_id.eq(task.note_id) & NoteTask::line.eq(task.line))
        .first()
        .await?
        .expect("re-indexed task exists");
    assert_eq!(refreshed_task.status, TaskStatus::Done);
    let raw = vault.read_file("00_raw/inbox/2026-12-13-capture.md")?;
    assert!(raw.contains("- [x] Triage capture"));

    // Search JSON endpoint
    let search_res = app
        .get("/v/personal/search?q=Ownership&mode=text&limit=10")
        .acting_as(&user)
        .await;
    search_res.assert_ok();
    let payload = search_res.json();
    assert_eq!(payload["query"], "Ownership");
    assert_eq!(payload["mode"], "text");
    assert!(!payload["results"].as_array().expect("results array").is_empty());

    let hybrid_res = app
        .get("/v/personal/search?q=borrowing&mode=hybrid")
        .acting_as(&user)
        .await;
    hybrid_res.assert_ok();
    assert_eq!(hybrid_res.json()["mode"], "hybrid");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn api_tokens_lifecycle_enforces_ownership_and_hides_hashes(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let owner = User::factory().create().await?;
    let other_user = User::factory().create().await?;
    let ctx = app::testing::vault_context().await?;

    // Reject empty or unknown abilities
    app.post("/api-tokens")
        .acting_as(&owner)
        .from("/api-tokens")
        .json(json!({ "name": "bad", "abilities": ["admin"], "vault_ids": [ctx.id()] }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["abilities"]);

    // Reject missing vault_ids
    app.post("/api-tokens")
        .acting_as(&owner)
        .from("/api-tokens")
        .json(json!({ "name": "no-vault", "abilities": ["mcp"], "vault_ids": [] }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["vault_ids"]);

    // Create token -> flashes created_token once and redirects to /api-tokens
    let created = app
        .post("/api-tokens")
        .acting_as(&owner)
        .json(json!({ "name": "Desktop MCP", "abilities": ["mcp", "capture"], "vault_ids": [ctx.id()] }))
        .follow_redirects()
        .await;

    created
        .assert_ok()
        .assert_inertia()
        .component("ApiTokens/Index")
        .has_flash("created_token")
        .has_flash("toast")
        .has_count("tokens", 1)
        .first("tokens", |tok| {
            tok.equals("name", "Desktop MCP").missing("token_hash").etc()
        });

    let token = ApiToken::query()
        .filter(ApiToken::user_id.eq(owner.id))
        .first()
        .await?
        .expect("token row created");

    // Another user cannot revoke owner's token -> 403
    app.delete(format!("/api-tokens/{}", token.id))
        .acting_as(&other_user)
        .await
        .assert_forbidden();

    // Owner can revoke token
    let revoked = app
        .delete(format!("/api-tokens/{}", token.id))
        .acting_as(&owner)
        .follow_redirects()
        .await;

    revoked
        .assert_ok()
        .assert_inertia()
        .component("ApiTokens/Index")
        .has_count("tokens", 0)
        .has_flash("toast");

    assert!(ApiToken::find(token.id).await?.is_none());

    // Verify existing token created outside still works for ownership test
    let (_, hash) = ApiToken::generate_token();
    let second = create!(ApiToken {
        user_id: owner.id,
        name: "cli",
        token_hash: &hash,
        abilities: json!(["harvest"]),
    })
    .await?;
    assert_eq!(second.user_id, owner.id);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn vault_syncs_and_index_rebuilds_flash_toast_and_redirect_back(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let _ctx = app::testing::vault_context().await?;

    // Vault sync when temp vault is not a git repo must NOT 500; flashes informative toast and redirects back.
    let sync_res = app
        .post("/v/personal/vault-syncs")
        .acting_as(&user)
        .from("/v/personal/dashboard")
        .follow_redirects()
        .await;
    sync_res
        .assert_ok()
        .assert_inertia()
        .component("Dashboard/Show")
        .has_flash("toast");

    // Index rebuild dispatches RebuildIndex job, flashes toast, redirects back.
    let queue = queue::fake();
    let rebuild_res = app
        .post("/v/personal/index-rebuilds")
        .acting_as(&user)
        .from("/v/personal/notes")
        .follow_redirects()
        .await;
    rebuild_res
        .assert_ok()
        .assert_inertia()
        .component("Notes/Index")
        .has_flash("toast");

    queue.assert_pushed_where::<RebuildIndex>(|job| !job.force);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn vaults_web_crud_provisioning_and_archiving_enforce_ownership(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let owner = User::factory().create().await?;
    let other_user = User::factory().create().await?;
    let personal_ctx = app::testing::vault_context().await?;

    // Create page renders Vaults/Create
    app.get("/vaults/create")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Vaults/Create")
        .has("app_url");

    // Reserved slug rejected
    app.post("/vaults")
        .acting_as(&owner)
        .from("/vaults/create")
        .json(json!({
            "name": "API",
            "slug": "api",
            "kind": "work",
            "is_default": false,
            "notify_telegram": false
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["slug"]);

    // Create new work vault via provision_vault (no filesystem path accepted from client)
    let created = app
        .post("/vaults")
        .acting_as(&owner)
        .json(json!({
            "name": "Kantor Utama",
            "slug": "kantor-utama",
            "kind": "work",
            "is_default": false,
            "notify_telegram": true
        }))
        .follow_redirects()
        .await;

    created
        .assert_ok()
        .assert_inertia()
        .component("Vaults/Index")
        .has_count("vaults", 2)
        .has_flash("toast");

    let kantor = VaultRecord::find_by_slug("kantor-utama")
        .await?
        .expect("kantor-utama provisioned");
    assert_eq!(kantor.root_path, "kantor-utama");
    assert_eq!(kantor.kind, "work");
    assert!(kantor.notify_telegram);
    assert!(!kantor.is_default);

    // Other user cannot access owner's vault routes or edit/archive it -> 404
    app.get("/v/kantor-utama/dashboard")
        .acting_as(&other_user)
        .await
        .assert_not_found();
    app.put(format!("/vaults/{}", kantor.id))
        .acting_as(&other_user)
        .json(json!({ "name": "Hijack", "is_default": false, "notify_telegram": false }))
        .await
        .assert_not_found();
    app.delete(format!("/vaults/{}", kantor.id))
        .acting_as(&other_user)
        .await
        .assert_not_found();

    // Update display name and make kantor-utama default
    app.put(format!("/vaults/{}", kantor.id))
        .acting_as(&owner)
        .json(json!({
            "name": "Kantor Baru",
            "is_default": true,
            "notify_telegram": false
        }))
        .await
        .assert_redirect_to("/vaults");

    let kantor_updated = VaultRecord::find_or_fail(kantor.id).await?;
    let personal_updated = VaultRecord::find_or_fail(personal_ctx.id()).await?;
    assert_eq!(kantor_updated.name, "Kantor Baru");
    assert!(kantor_updated.is_default);
    assert!(!kantor_updated.notify_telegram);
    assert!(!personal_updated.is_default);

    // Root `/` now redirects to `/v/kantor-utama/dashboard`
    app.get("/")
        .acting_as(&owner)
        .await
        .assert_redirect_to("/v/kantor-utama/dashboard");

    // Cannot archive the default vault
    app.delete(format!("/vaults/{}", kantor.id))
        .acting_as(&owner)
        .from("/vaults")
        .await
        .assert_redirect_back_with_errors(&["vault"]);

    // Can archive non-default vault (`personal`), preserving data while blocking web access (404)
    app.delete(format!("/vaults/{}", personal_ctx.id()))
        .acting_as(&owner)
        .follow_redirects()
        .await
        .assert_ok()
        .assert_inertia()
        .component("Vaults/Index")
        .has_count("vaults", 1)
        .has_count("archived_vaults", 1)
        .has_flash("toast");

    app.get("/v/personal/dashboard")
        .acting_as(&owner)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn integrations_page_exposes_vault_scoped_audit_summary_and_recall_isolation(
    app: Application,
) -> laravel::Result<()> {
    use app::actions::context_recall::{RecallContextOptions, recall_context};
    use app::models::McpAuditLog;
    use app::vault::{VaultContext, build_initialize_instructions};

    let (_vault, _guard) = test_vault();
    let owner = User::factory().create().await?;
    let personal_ctx = app::testing::vault_context().await?;

    // Provision a second vault for the same user to verify strict isolation.
    app.post("/vaults")
        .acting_as(&owner)
        .json(json!({
            "name": "Work Vault",
            "slug": "work",
            "kind": "work",
            "notify_telegram": false
        }))
        .await
        .assert_redirect_to("/vaults");

    let work_record = VaultRecord::find_by_slug("work").await?.expect("work vault");
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let work_fs = work_record.open_fs(&cfg.vaults_root)?;
    work_fs.write_atomic("AGENTS.md", "# Work Secret Rules\nWork-only directive.\n", true)?;
    work_fs.write_atomic("ACTIVE_STATE.md", "Work-only active state.\n", true)?;
    personal_ctx
        .fs()
        .write_atomic("AGENTS.md", "# Personal Rules\nPersonal-only directive.\n", true)?;

    // Verify initialize.instructions and recall_context isolation.
    let personal_instr = build_initialize_instructions(&personal_ctx);
    assert!(personal_instr.contains("Personal-only directive"));
    assert!(!personal_instr.contains("Work-only directive"));

    let personal_brief = recall_context(&personal_ctx, &RecallContextOptions::default()).await?;
    assert!(
        personal_brief
            .active_state
            .as_deref()
            .is_none_or(|s| !s.contains("Work-only active state"))
    );
    let _ = VaultContext::id(&personal_ctx);

    // Record audit logs in both vaults and verify /v/personal/integrations only aggregates personal vault logs.
    create!(McpAuditLog {
        vault_id: personal_ctx.id(),
        api_token_id: None,
        tool: "recall_context",
        path_hash: None,
        ok: true,
        error_code: None,
    })
    .await?;
    create!(McpAuditLog {
        vault_id: work_record.id,
        api_token_id: None,
        tool: "work_secret_tool",
        path_hash: None,
        ok: false,
        error_code: Some("tool_error"),
    })
    .await?;

    app.get("/v/personal/integrations")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Integrations/Index")
        .equals("audit_summary.total_calls", 1)
        .equals("audit_summary.error_count", 0)
        .equals("audit_summary.top_tools.0.tool", "recall_context");

    app.get("/v/work/integrations")
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Integrations/Index")
        .equals("audit_summary.total_calls", 1)
        .equals("audit_summary.error_count", 1)
        .equals("audit_summary.top_tools.0.tool", "work_secret_tool");

    Ok(())
}
