use std::path::PathBuf;

use app::config::VaultConfig;
use app::jobs::RebuildIndex;
use app::models::{ApiToken, Note, NoteTask, TaskStatus, User};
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
        "/notes",
        "/notes/create",
        "/graph",
        "/tasks",
        "/integrations",
        "/api-tokens",
    ] {
        app.get(path).await.assert_redirect_to("/login");
    }

    app.get("/search?q=rust").await.assert_redirect_to("/login");
    app.post("/notes")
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

    app.get("/")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Dashboard/Show")
        .has("name")
        .equals("auth.user.id", user.id)
        .equals("auth.user.name", user.name.clone())
        .equals("auth.user.email", user.email.clone())
        .missing("auth.user.password")
        .missing("auth.user.remember_token");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn dashboard_and_graph_and_integrations_render_expected_props(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    seed_sample_vault(&vault).await?;
    let user = User::factory().create().await?;

    app.get("/")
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

    app.get("/graph")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Graph/Show")
        .has_count("nodes", 2)
        .has_count("edges", 1)
        .equals("broken_links_count", 1)
        .has_count("folders", 2);

    app.get("/integrations")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Integrations/Index")
        .has("app_url")
        .has("mcp_endpoint")
        .has("capture_endpoint")
        .has("web_clip_endpoint")
        .has("telegram_webhook_endpoint")
        .has("tools");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn notes_crud_validation_and_filtering_work_end_to_end(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    seed_sample_vault(&vault).await?;
    let user = User::factory().create().await?;

    // Index + filter by folder/tag/q
    app.get("/notes?folder=02_wiki&tag=rust&q=Ownership")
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
    app.get("/notes/create?folder=02_wiki")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Notes/Create")
        .equals("default_folder", "02_wiki")
        .has("folders");

    // Path traversal rejected as validation error
    app.post("/notes")
        .acting_as(&user)
        .from("/notes/create")
        .form([("path", "../escape.md"), ("title", "Bad"), ("content", "nope")])
        .await
        .assert_redirect_back_with_errors(&["path"]);

    // Duplicate path rejected as validation error
    app.post("/notes")
        .acting_as(&user)
        .from("/notes/create")
        .form([("path", "02_wiki/rust-notes"), ("title", "Dup"), ("content", "dup")])
        .await
        .assert_redirect_back_with_errors(&["path"]);

    // Store valid note (auto-adds .md, indexes synchronously, flashes toast, redirects to /notes/{id})
    let created = app
        .post("/notes")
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
    app.get(format!("/notes/{}/edit", new_note.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Notes/Edit")
        .equals("note.id", new_note.id)
        .has("content");

    // Update note
    let updated = app
        .put(format!("/notes/{}", new_note.id))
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
        .delete(format!("/notes/{}", new_note.id))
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
    seed_sample_vault(&vault).await?;
    let user = User::factory().create().await?;

    app.get("/tasks?priority=high")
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
        .put(format!("/tasks/{}", task.id))
        .acting_as(&user)
        .from("/tasks")
        .form([("status", "done")])
        .await;
    toggled.assert_redirect_to("/tasks");

    let refreshed_task = NoteTask::query()
        .filter(NoteTask::note_id.eq(task.note_id) & NoteTask::line.eq(task.line))
        .first()
        .await?
        .expect("re-indexed task exists");
    assert_eq!(refreshed_task.status, TaskStatus::Done);
    let raw = vault.read_file("00_raw/inbox/2026-12-13-capture.md")?;
    assert!(raw.contains("- [x] Triage capture"));

    // Search JSON endpoint
    let search_res = app.get("/search?q=Ownership&mode=text&limit=10").acting_as(&user).await;
    search_res.assert_ok();
    let payload = search_res.json();
    assert_eq!(payload["query"], "Ownership");
    assert_eq!(payload["mode"], "text");
    assert!(!payload["results"].as_array().expect("results array").is_empty());

    let hybrid_res = app.get("/search?q=borrowing&mode=hybrid").acting_as(&user).await;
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

    // Vault sync when temp vault is not a git repo must NOT 500; flashes informative toast and redirects back.
    let sync_res = app
        .post("/vault-syncs")
        .acting_as(&user)
        .from("/")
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
        .post("/index-rebuilds")
        .acting_as(&user)
        .from("/notes")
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
