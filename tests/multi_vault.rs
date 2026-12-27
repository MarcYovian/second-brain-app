use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::Command;

use app::actions::capture_text;
use app::config::VaultConfig;
use app::jobs::{GenerateWeeklyReview, IndexNote, RebuildIndex, RemoveNote, SynthesizeInbox};
use app::models::{
    ApiToken, ApiTokenVault, AutomationRun, AutomationTrigger, McpAuditLog, Note, OAuthClient, User, VaultRecord,
};
use app::services::Embedder;
use app::vault::{
    ComplexFilter, PeriodType, ProvisionVaultRequest, RESERVED_SLUGS, complex_search, derive_slug, hybrid_search,
    index_full_vault, index_single_note, normalize_host, periodic_note_path, provision_vault, remove_note, scope,
    search_by_tag, simple_search, validate_custom_host, validate_slug, vault_trusted_hosts,
};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::db;
use laravel::http::{StatusCode, client};
use laravel::model::{create, update};
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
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
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .create()
}

fn vaults_guard() -> (VaultConfig, VaultGuard) {
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let guard = VaultGuard(cfg.vaults_root.clone());
    (cfg, guard)
}

#[laravel::test(app = isolated_vault_app)]
async fn provision_vault_scaffolds_para_git_work_rules_and_cleans_up_on_db_failure(
    _app: Application,
) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    // 1. Slug derivation & sanitization (spaces, uppercase, unicode, traversal chars)
    assert_eq!(derive_slug("Kantor A")?, "kantor-a");
    assert_eq!(derive_slug("  ../Café & Co!! ")?, "cafe-co");
    assert!(derive_slug("a").is_err(), "single char slug must be rejected");
    for reserved in RESERVED_SLUGS {
        assert!(
            validate_slug(reserved).is_err(),
            "reserved slug `{reserved}` must be rejected"
        );
    }

    // 2. Provision a `work` vault
    let work_vault = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Kantor A",
            slug: None,
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    assert_eq!(work_vault.slug, "kantor-a");
    assert_eq!(work_vault.root_path, "kantor-a");
    assert_eq!(work_vault.kind, "work");
    assert!(!work_vault.is_default);
    assert!(!work_vault.notify_telegram);
    assert_eq!(work_vault.settings["template_version"], 1);

    let work_dir = cfg.vaults_root.join("kantor-a");
    for expected in [
        "README.md",
        "AGENTS.md",
        "INDEX.md",
        "ACTIVE_STATE.md",
        "LOG.md",
        ".gitignore",
        "00_raw/inbox/README.md",
        "01_projects/_template.md",
        "02_wiki/areas/.gitkeep",
        "02_wiki/concepts/.gitkeep",
        "02_wiki/entities/.gitkeep",
        "02_wiki/resources/.gitkeep",
        "02_wiki/architecture/.gitkeep",
        "02_wiki/standards/.gitkeep",
        "02_wiki/topics/.gitkeep",
        "02_wiki/user/.gitkeep",
        "03_daily/.gitkeep",
        "04_archive/.gitkeep",
    ] {
        assert!(work_dir.join(expected).is_file(), "missing template file: {expected}");
    }

    let readme = std::fs::read_to_string(work_dir.join("README.md"))?;
    assert!(readme.contains("Kantor A"));
    assert!(readme.contains("kantor-a"));
    assert!(!readme.contains("{{name}}"));

    let log_md = std::fs::read_to_string(work_dir.join("LOG.md"))?;
    assert!(log_md.contains("[scaffold]"));
    assert!(!log_md.contains("{{created_on}}"));

    let work_agents = std::fs::read_to_string(work_dir.join("AGENTS.md"))?;
    assert!(work_agents.contains("Confidentiality & Data Isolation (Work Vault)"));
    assert!(work_agents.contains("/api/v/kantor-a/mcp"));

    // Verify git init on `main` with initial commit
    let branch_out = Command::new("git")
        .current_dir(&work_dir)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()?;
    assert!(branch_out.status.success());
    assert_eq!(String::from_utf8_lossy(&branch_out.stdout).trim(), "main");

    let log_out = Command::new("git")
        .current_dir(&work_dir)
        .args(["log", "-1", "--pretty=%s"])
        .output()?;
    assert!(log_out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&log_out.stdout).trim(),
        "chore: scaffold vault kantor-a"
    );

    // Newly provisioned vault is indexed right away
    let work_ctx = app::testing::vault_context_for(&work_vault)?;
    assert!(scope::notes(&work_ctx).count().await? >= 6);

    // 3. Provision a `personal` vault and verify no work confidentiality section
    let personal_vault = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Personal Space",
            slug: Some("personal"),
            kind: "personal",
            is_default: true,
            notify_telegram: true,
        },
        &cfg,
    )
    .await?;
    let personal_agents = std::fs::read_to_string(cfg.vaults_root.join("personal/AGENTS.md"))?;
    assert!(!personal_agents.contains("Confidentiality & Data Isolation (Work Vault)"));
    assert!(personal_vault.is_default);

    // 4. Duplicate slug rejected without modifying existing folder
    let dup_err = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Kantor A Duplicate",
            slug: Some("kantor-a"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await;
    assert!(dup_err.is_err());

    // 5. Pre-existing folder on disk rejected without overwriting
    let pre_existing = cfg.vaults_root.join("taken-dir");
    std::fs::create_dir_all(&pre_existing)?;
    std::fs::write(pre_existing.join("keep.txt"), "do-not-touch")?;
    let pre_err = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Taken Dir",
            slug: Some("taken-dir"),
            kind: "personal",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await;
    assert!(pre_err.is_err());
    assert_eq!(std::fs::read_to_string(pre_existing.join("keep.txt"))?, "do-not-touch");

    // 6. DB failure after rename cleans up the scaffolded directory
    let ghost_err = provision_vault(
        ProvisionVaultRequest {
            user_id: 999_999_999,
            name: "Ghost Vault",
            slug: Some("ghost-vault"),
            kind: "personal",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await;
    assert!(ghost_err.is_err());
    assert!(
        !cfg.vaults_root.join("ghost-vault").exists(),
        "failed DB insert must clean up directory on disk"
    );

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn data_isolation_and_web_idor_and_composite_fk_constraints_hold(app: Application) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    let vault_a = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Personal",
            slug: Some("personal"),
            kind: "personal",
            is_default: true,
            notify_telegram: true,
        },
        &cfg,
    )
    .await?;
    let vault_b = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Kantor",
            slug: Some("kantor"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    // Partial unique index prevents a second default vault for the same user
    let second_default = create!(VaultRecord {
        user_id: user.id,
        slug: "freelance",
        name: "Freelance",
        root_path: "freelance",
        kind: "freelance",
        is_default: true,
        notify_telegram: false,
        settings: json!({}),
    })
    .await;
    assert!(
        second_default.is_err(),
        "partial unique index must reject second default"
    );

    let ctx_a = app::testing::vault_context_for(&vault_a)?;
    let ctx_b = app::testing::vault_context_for(&vault_b)?;

    // Same relative note path in both vaults with distinct secret keywords
    ctx_a.fs().write_atomic(
        "02_wiki/shared.md",
        "---\ntitle: Personal Shared\ntags:\n  - shared-tag\n---\n\nPersonalSecretTokenAlpha [[target-only-a]].\n- [ ] Personal task [high]\n",
        true,
    )?;
    ctx_b.fs().write_atomic(
        "02_wiki/shared.md",
        "---\ntitle: Kantor Shared\ntags:\n  - shared-tag\n---\n\nKantorSecretTokenBeta [[target-only-b]].\n- [ ] Kantor task [high]\n",
        true,
    )?;
    ctx_b.fs().write_atomic(
        "02_wiki/target-only-b.md",
        "---\ntitle: Kantor Target\ntags:\n  - kantor\n---\nOnly inside kantor.\n",
        true,
    )?;

    index_full_vault(&ctx_a, true).await?;
    index_full_vault(&ctx_b, true).await?;

    // 1. Search isolation across hybrid, simple, tag, and complex search
    let hits_a = hybrid_search(&ctx_a, "KantorSecretTokenBeta", 10, 0.0, None).await?;
    assert!(hits_a.is_empty());

    let simple_a = simple_search(&ctx_a, "KantorSecretTokenBeta", 10).await?;
    assert!(simple_a.is_empty());

    let hits_b = hybrid_search(&ctx_b, "KantorSecretTokenBeta", 10, 0.0, None).await?;
    assert_eq!(hits_b.len(), 1);
    assert_eq!(hits_b[0].path, "02_wiki/shared.md");

    let tag_a = search_by_tag(&ctx_a, "shared-tag", false).await?;
    assert_eq!(tag_a.len(), 1);
    assert_eq!(tag_a[0].vault_id, vault_a.id);

    let complex_a = complex_search(
        &ctx_a,
        &ComplexFilter {
            regex: Some("KantorSecretTokenBeta".into()),
            ..Default::default()
        },
        10,
    )
    .await?;
    assert!(complex_a.is_empty());

    // 2. Scoped remove_note does not delete the same path in vault B
    assert!(remove_note(&ctx_a, "02_wiki/shared.md").await?);
    assert!(
        scope::notes(&ctx_b)
            .filter(Note::path.eq("02_wiki/shared.md"))
            .first()
            .await?
            .is_some()
    );

    // Re-index vault A's shared.md for FK & IDOR checks
    index_single_note(&ctx_a, "02_wiki/shared.md", true).await?;
    let note_a = scope::notes(&ctx_a)
        .filter(Note::path.eq("02_wiki/shared.md"))
        .first()
        .await?
        .expect("note A");
    let note_b = scope::notes(&ctx_b)
        .filter(Note::path.eq("02_wiki/shared.md"))
        .first()
        .await?
        .expect("note B");

    // 3. Composite FK rejects cross-vault references at DB level
    let va_id = vault_a.id;
    let nb_id = note_b.id;
    let na_id = note_a.id;

    let cross_chunk = db::query!(
        "INSERT INTO note_chunks (vault_id, note_id, position, heading, breadcrumb, content, created_at, updated_at)
         VALUES ({va_id}, {nb_id}, 99, 'x', 'x', 'x', NOW(), NOW())"
    )
    .insert()
    .await;
    assert!(cross_chunk.is_err(), "composite FK must reject cross-vault note_chunk");

    let cross_task = db::query!(
        "INSERT INTO note_tasks (vault_id, note_id, line, text, status, priority, created_at, updated_at)
         VALUES ({va_id}, {nb_id}, 1, 'x', 'todo', 'medium', NOW(), NOW())"
    )
    .insert()
    .await;
    assert!(cross_task.is_err(), "composite FK must reject cross-vault note_task");

    let cross_link = db::query!(
        "INSERT INTO note_links (vault_id, source_note_id, target_path, target_note_id, line, context, created_at, updated_at)
         VALUES ({va_id}, {na_id}, 'shared', {nb_id}, 1, 'x', NOW(), NOW())"
    )
    .insert()
    .await;
    assert!(
        cross_link.is_err(),
        "composite FK must reject cross-vault target_note_id"
    );

    // 4. Web IDOR check: default vault (personal = vault_a) cannot access note_b by id
    app.get(format!("/notes/{nb_id}"))
        .acting_as(&user)
        .await
        .assert_redirect_to(format!("/v/personal/notes/{nb_id}"));
    app.get(format!("/v/personal/notes/{nb_id}"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.get(format!("/v/personal/notes/{nb_id}/edit"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.put(format!("/v/personal/notes/{nb_id}"))
        .acting_as(&user)
        .json(json!({ "content": "hijack" }))
        .await
        .assert_not_found();
    app.delete(format!("/v/personal/notes/{nb_id}"))
        .acting_as(&user)
        .await
        .assert_not_found();

    // 4b. Web HTTP isolation for Dashboard, Tasks, Graph, and Task IDOR across vaults
    let task_b = scope::tasks(&ctx_b).first().await?.expect("kantor task");
    app.put(format!("/v/personal/tasks/{}", task_b.id))
        .acting_as(&user)
        .json(json!({ "status": "done" }))
        .await
        .assert_not_found();

    let dash_a = app.get("/v/personal/dashboard").acting_as(&user).await;
    dash_a
        .assert_ok()
        .assert_inertia()
        .component("Dashboard/Show")
        .equals("currentVault.slug", "personal");
    let dash_a_body = dash_a.text();
    assert!(dash_a_body.contains("Personal Shared"));
    assert!(!dash_a_body.contains("Kantor Shared"));
    assert!(!dash_a_body.contains("Kantor task"));

    let dash_b = app.get("/v/kantor/dashboard").acting_as(&user).await;
    dash_b
        .assert_ok()
        .assert_inertia()
        .component("Dashboard/Show")
        .equals("currentVault.slug", "kantor");
    let dash_b_body = dash_b.text();
    assert!(dash_b_body.contains("Kantor Shared"));
    assert!(dash_b_body.contains("Kantor task"));
    assert!(!dash_b_body.contains("Personal Shared"));
    assert!(!dash_b_body.contains("Personal task"));

    let tasks_a_body = app.get("/v/personal/tasks").acting_as(&user).await.assert_ok().text();
    assert!(tasks_a_body.contains("Personal task"));
    assert!(!tasks_a_body.contains("Kantor task"));

    let tasks_b_body = app.get("/v/kantor/tasks").acting_as(&user).await.assert_ok().text();
    assert!(tasks_b_body.contains("Kantor task"));
    assert!(!tasks_b_body.contains("Personal task"));

    let graph_a_body = app.get("/v/personal/graph").acting_as(&user).await.assert_ok().text();
    assert!(graph_a_body.contains("Personal Shared"));
    assert!(!graph_a_body.contains("Kantor Shared"));
    assert!(!graph_a_body.contains("Kantor Target"));

    let graph_b_body = app.get("/v/kantor/graph").acting_as(&user).await.assert_ok().text();
    assert!(graph_b_body.contains("Kantor Shared"));
    assert!(graph_b_body.contains("Kantor Target"));
    assert!(!graph_b_body.contains("Personal Shared"));

    // Token grant pivot helper works
    let (_plain, hash) = ApiToken::generate_token();
    let token = create!(ApiToken {
        user_id: user.id,
        name: "kantor-token",
        token_hash: &hash,
        abilities: json!(["mcp"]),
    })
    .await?;
    ApiTokenVault::grant(token.id, vault_b.id, Some(json!(["mcp"]))).await?;
    let granted_vaults = token.vaults().await?;
    assert_eq!(granted_vaults.len(), 1);
    assert_eq!(granted_vaults[0].slug, "kantor");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn vault_record_open_fs_rejects_traversal_absolute_and_symlink_escapes(_app: Application) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    let outside_dir = TempDir::new()?;
    let escape_link = cfg.vaults_root.join("escape-link");
    symlink(outside_dir.path(), &escape_link)?;

    for (slug, bad_root) in [
        ("bad-parent", "../outside"),
        ("bad-abs", "/etc"),
        ("bad-dot", "."),
        ("bad-backslash", "a\\b"),
        ("bad-symlink", "escape-link"),
    ] {
        let rec = create!(VaultRecord {
            user_id: user.id,
            slug,
            name: slug,
            root_path: bad_root,
            kind: "personal",
            is_default: false,
            notify_telegram: false,
            settings: json!({}),
        })
        .await?;

        assert!(
            rec.open_fs(&cfg.vaults_root).is_err(),
            "open_fs must reject bad root_path `{bad_root}`"
        );
    }

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn nested_vault_roots_are_rejected_by_adopt_and_provision(app: Application) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    let _parent = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Parent Vault",
            slug: Some("parent"),
            kind: "personal",
            is_default: true,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    let nested_dir = cfg.vaults_root.join("parent/nested");
    std::fs::create_dir_all(&nested_dir)?;
    app.command("vault:adopt --slug nested --path parent/nested")
        .await
        .assert_failed()
        .assert_error_output_contains("nested");

    let _wrapper = create!(VaultRecord {
        user_id: user.id,
        slug: "team-space",
        name: "Team Space",
        root_path: "team/space",
        kind: "work",
        is_default: false,
        notify_telegram: false,
        settings: json!({}),
    })
    .await?;
    let nested_provision = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Team",
            slug: Some("team"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await;
    assert!(
        nested_provision.is_err(),
        "provision_vault must reject root that nests an existing vault"
    );

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn migration_schema_constraints_and_empty_users_backfill_guard_hold(_app: Application) -> laravel::Result<()> {
    // 1. Empty-users backfill guard leaves `vaults` empty on fresh migration
    assert_eq!(VaultRecord::query().count().await?, 0);

    // 2. Partial unique index `vaults_one_default` exists
    let has_default_idx = db::query!(
        "SELECT count(*)::bigint FROM pg_indexes WHERE tablename = 'vaults' AND indexname = 'vaults_one_default'"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(has_default_idx, Some(1));

    // 3. `vault_id` is NOT NULL on all 7 scoped tables and nullable on `automation_runs`
    for table_name in [
        "notes",
        "note_chunks",
        "note_links",
        "note_tasks",
        "inbox_items",
        "oauth_auth_codes",
        "oauth_refresh_tokens",
    ] {
        let nullable = db::query!(
            "SELECT is_nullable FROM information_schema.columns WHERE table_schema = 'public' AND table_name = {table_name} AND column_name = 'vault_id'"
        )
        .scalar::<String>()
        .await?;
        assert_eq!(
            nullable.as_deref(),
            Some("NO"),
            "{table_name}.vault_id must be NOT NULL"
        );
    }

    let runs_nullable = db::query!(
        "SELECT is_nullable FROM information_schema.columns WHERE table_schema = 'public' AND table_name = 'automation_runs' AND column_name = 'vault_id'"
    )
    .scalar::<String>()
    .await?;
    assert_eq!(
        runs_nullable.as_deref(),
        Some("YES"),
        "automation_runs.vault_id must stay nullable"
    );

    // 4. Composite FKs reference `notes(vault_id, id)`
    let composite_fk_count = db::query!(
        "SELECT count(*)::bigint
         FROM pg_constraint c
         JOIN pg_class src ON src.oid = c.conrelid
         JOIN pg_class dst ON dst.oid = c.confrelid
         WHERE c.contype = 'f'
           AND dst.relname = 'notes'
           AND array_length(c.conkey, 1) = 2
           AND src.relname IN ('note_chunks', 'note_links', 'note_tasks', 'inbox_items')"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(
        composite_fk_count,
        Some(5),
        "expected 5 composite FKs referencing notes(vault_id, id)"
    );

    Ok(())
}

fn oauth_configured_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    app::testing::configure()
        .with_env("APP_URL", "https://brain.example.com")
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("TELEGRAM_WEBHOOK_SECRET", "tg-multi-vault-secret")
        .with_env("TELEGRAM_ALLOWED_CHAT_ID", "555666")
        .create()
}

fn extract_query_param(location: &str, key: &str) -> Option<String> {
    let (_, query) = location.split_once('?')?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=')
            && k == key
        {
            return Some(v.to_string());
        }
    }
    None
}

#[laravel::test(app = isolated_vault_app)]
async fn token_vault_grants_and_per_vault_abilities_enforce_404_isolation(app: Application) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    let vault_a = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Personal",
            slug: Some("personal"),
            kind: "personal",
            is_default: true,
            notify_telegram: true,
        },
        &cfg,
    )
    .await?;
    let vault_b = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Kantor",
            slug: Some("kantor"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    let ctx_a = app::testing::vault_context_for(&vault_a)?;
    let ctx_b = app::testing::vault_context_for(&vault_b)?;
    ctx_a.fs().write_atomic(
        "02_wiki/secret.md",
        "---\ntitle: Personal Secret\n---\nPersonalOnlyToken111\n",
        true,
    )?;
    ctx_b.fs().write_atomic(
        "02_wiki/secret.md",
        "---\ntitle: Kantor Secret\n---\nKantorOnlyToken222\n",
        true,
    )?;
    index_single_note(&ctx_a, "02_wiki/secret.md", true).await?;
    index_single_note(&ctx_b, "02_wiki/secret.md", true).await?;

    // 1. Token granted ONLY personal (`vault_a`)
    let (plain_a, hash_a) = ApiToken::generate_token();
    let token_a = create!(ApiToken {
        user_id: user.id,
        name: "personal-only",
        token_hash: &hash_a,
        abilities: json!(["mcp", "capture", "harvest"]),
    })
    .await?;
    ApiTokenVault::grant(token_a.id, vault_a.id, None).await?;

    // initialize returns vault-scoped serverInfo.name + instructions
    let init = app
        .post("/api/v/personal/mcp")
        .token(&plain_a)
        .json(
            json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
        )
        .await;
    init.assert_ok();
    let init_json: Value = init.json();
    assert_eq!(init_json["result"]["serverInfo"]["name"], "second-brain:personal");
    let instructions = init_json["result"]["instructions"]
        .as_str()
        .expect("instructions string");
    assert!(instructions.starts_with("Vault: Personal (personal). All paths are relative to this vault."));
    assert!(instructions.contains("recall_context"));
    assert!(instructions.chars().count() <= 2000);

    // tools/call search only returns personal note and records McpAuditLog
    let search_call = app
        .post("/api/v/personal/mcp")
        .token(&plain_a)
        .json(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "simple_search", "arguments": { "query": "KantorOnlyToken222" } }
        }))
        .await;
    search_call.assert_ok();
    let search_text = search_call.json()["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(!search_text.contains("KantorOnlyToken222"));

    let audit = McpAuditLog::query()
        .filter(McpAuditLog::vault_id.eq(vault_a.id) & McpAuditLog::api_token_id.eq(Some(token_a.id)))
        .first()
        .await?
        .expect("McpAuditLog created");
    assert_eq!(audit.tool, "simple_search");
    assert!(audit.ok);
    assert!(audit.error_code.is_none());

    // Token A hitting ungranted vault `kantor` -> 404 (not 403!) across MCP & capture/harvest
    app.post("/api/v/kantor/mcp")
        .token(&plain_a)
        .json(json!({ "jsonrpc": "2.0", "id": 3, "method": "ping", "params": {} }))
        .await
        .assert_not_found();
    app.post("/api/v/kantor/captures")
        .token(&plain_a)
        .json(json!({ "title": "Nope", "text": "Nope" }))
        .await
        .assert_not_found();
    app.post("/api/v/kantor/web-clips")
        .token(&plain_a)
        .json(json!({ "url": "https://example.com", "content": "Nope" }))
        .await
        .assert_not_found();
    app.post("/api/v/kantor/daily-harvests")
        .token(&plain_a)
        .json(json!({ "items": [{ "source": "git", "text": "Nope" }] }))
        .await
        .assert_not_found();

    // Nonexistent and malformed slugs -> 404 (identical to ungranted vault)
    app.post("/api/v/does-not-exist/mcp")
        .token(&plain_a)
        .json(json!({ "jsonrpc": "2.0", "id": 4, "method": "ping", "params": {} }))
        .await
        .assert_not_found();
    app.post("/api/v/INVALID_SLUG/mcp")
        .token(&plain_a)
        .json(json!({ "jsonrpc": "2.0", "id": 5, "method": "ping", "params": {} }))
        .await
        .assert_not_found();

    // 2. Token with 0 grants -> 404 on /api/v/{slug}/* and 400 on legacy /api/mcp
    let (plain_zero, hash_zero) = ApiToken::generate_token();
    create!(ApiToken {
        user_id: user.id,
        name: "zero-grants",
        token_hash: &hash_zero,
        abilities: json!(["*"]),
    })
    .await?;

    app.post("/api/v/personal/mcp")
        .token(&plain_zero)
        .json(json!({ "jsonrpc": "2.0", "id": 6, "method": "ping", "params": {} }))
        .await
        .assert_not_found();

    let zero_legacy = app
        .post("/api/mcp")
        .token(&plain_zero)
        .json(json!({ "jsonrpc": "2.0", "id": 7, "method": "ping", "params": {} }))
        .await;
    zero_legacy.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(
        zero_legacy.json()["message"],
        "Ambiguous vault for token; use /api/v/{slug}/..."
    );

    // 3. Token with 2 grants & per-vault ability subset (personal: ["mcp"], kantor: ["capture"])
    let (plain_dual, hash_dual) = ApiToken::generate_token();
    let token_dual = create!(ApiToken {
        user_id: user.id,
        name: "dual-least-priv",
        token_hash: &hash_dual,
        abilities: json!(["mcp", "capture", "harvest"]),
    })
    .await?;
    ApiTokenVault::grant(token_dual.id, vault_a.id, Some(json!(["mcp"]))).await?;
    ApiTokenVault::grant(token_dual.id, vault_b.id, Some(json!(["capture"]))).await?;

    app.post("/api/v/personal/mcp")
        .token(&plain_dual)
        .json(json!({ "jsonrpc": "2.0", "id": 8, "method": "ping", "params": {} }))
        .await
        .assert_ok();
    app.post("/api/v/personal/captures")
        .token(&plain_dual)
        .json(json!({ "title": "Blocked", "text": "No capture on personal" }))
        .await
        .assert_forbidden();

    let _queue = laravel::queue::fake();
    let kantor_capture = app
        .post("/api/v/kantor/captures")
        .token(&plain_dual)
        .json(json!({ "title": "Kantor Idea", "text": "Captured in kantor" }))
        .await;
    kantor_capture.assert_created();
    let kantor_cap_path = kantor_capture.json()["data"]["path"].as_str().unwrap().to_string();
    assert!(ctx_b.fs().read_file(&kantor_cap_path).is_ok());
    assert!(ctx_a.fs().read_file(&kantor_cap_path).is_err());

    // Per-vault daily-harvests requires "harvest" ability and writes/indexes only in target vault
    let (plain_harvest_b, hash_harvest_b) = ApiToken::generate_token();
    let token_harvest_b = create!(ApiToken {
        user_id: user.id,
        name: "kantor-harvest",
        token_hash: &hash_harvest_b,
        abilities: json!(["harvest"]),
    })
    .await?;
    ApiTokenVault::grant(token_harvest_b.id, vault_b.id, None).await?;

    let harvest_ok = app
        .post("/api/v/kantor/daily-harvests")
        .token(&plain_harvest_b)
        .json(json!({
            "date": "2026-12-14",
            "items": [{ "source": "git", "text": "Kantor harvest item" }]
        }))
        .await;
    harvest_ok.assert_created();
    assert!(ctx_b.fs().read_file("03_daily/2026-12-14.md").is_ok());
    assert!(ctx_a.fs().read_file("03_daily/2026-12-14.md").is_err());

    let kantor_mcp_denied = app
        .post("/api/v/kantor/mcp")
        .token(&plain_dual)
        .json(json!({ "jsonrpc": "2.0", "id": 9, "method": "ping", "params": {} }))
        .await;
    kantor_mcp_denied.assert_forbidden().assert_header_contains(
        "www-authenticate",
        "/.well-known/oauth-protected-resource/api/v/kantor/mcp",
    );

    // Dual-grant token on legacy /api/mcp -> 400 ambiguous
    let dual_legacy = app
        .post("/api/mcp")
        .token(&plain_dual)
        .json(json!({ "jsonrpc": "2.0", "id": 10, "method": "ping", "params": {} }))
        .await;
    dual_legacy.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(
        dual_legacy.json()["message"],
        "Ambiguous vault for token; use /api/v/{slug}/..."
    );

    // 4. Archiving kantor returns 404 on /api/v/kantor/* and leaves dual-grant token with 1 active grant
    let mut kantor_mut = vault_b.clone();
    let archived_at = laravel::now().timestamp();
    update!(kantor_mut {
        archived_at: Some(archived_at),
    })
    .await?;

    app.post("/api/v/kantor/captures")
        .token(&plain_dual)
        .json(json!({ "title": "After Archive", "text": "Must 404" }))
        .await
        .assert_not_found();

    // Now only 1 active grant remains (personal), so legacy /api/mcp resolves personal!
    app.post("/api/mcp")
        .token(&plain_dual)
        .json(json!({ "jsonrpc": "2.0", "id": 11, "method": "ping", "params": {} }))
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = oauth_configured_vault_app)]
async fn oauth_per_vault_binds_resource_and_blocks_cross_vault_exchange_or_refresh(
    app: Application,
) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    let _vault_a = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Personal",
            slug: Some("personal"),
            kind: "personal",
            is_default: true,
            notify_telegram: true,
        },
        &cfg,
    )
    .await?;
    let vault_b = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Kantor",
            slug: Some("kantor"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    // 1. Unauthenticated /api/v/kantor/mcp returns vault-specific resource_metadata in WWW-Authenticate
    app.post("/api/v/kantor/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .await
        .assert_unauthorized()
        .assert_header_contains(
            "www-authenticate",
            "https://brain.example.com/.well-known/oauth-protected-resource/api/v/kantor/mcp",
        );

    // 2. Verify /.well-known/oauth-protected-resource/api/v/kantor/mcp returns vault-specific resource
    let meta_res = app.get("/.well-known/oauth-protected-resource/api/v/kantor/mcp").await;
    meta_res.assert_ok();
    assert_eq!(
        meta_res.json()["resource"],
        "https://brain.example.com/api/v/kantor/mcp"
    );

    let (client_id, secret_pair) = OAuthClient::generate_credentials(true);
    let (client_secret, secret_hash) = secret_pair.expect("secret");
    let redirect_uri = "https://claude.ai/api/mcp/auth_callback";
    create!(OAuthClient {
        user_id: user.id,
        name: "Claude Kantor",
        client_id: &client_id,
        client_secret_hash: Some(secret_hash.as_str()),
        redirect_uris: json!([redirect_uri]),
        is_dynamic: false,
    })
    .await?;

    let verifier = "multi-vault-pkce-verifier-string-over-43-characters";
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let kantor_resource = "https://brain.example.com/api/v/kantor/mcp";
    let personal_resource = "https://brain.example.com/api/v/personal/mcp";

    // 3. Unknown slug resource in /oauth/authorize redirects with invalid_target
    let bad_slug_auth = app
        .get(format!(
            "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri={redirect_uri}&scope=mcp&code_challenge={challenge}&code_challenge_method=S256&resource=https://brain.example.com/api/v/unknown/mcp"
        ))
        .acting_as(&user)
        .await;
    bad_slug_auth.assert_redirect();
    assert_eq!(
        extract_query_param(bad_slug_auth.header("location").unwrap(), "error").as_deref(),
        Some("invalid_target")
    );

    // 4. Consent screen receives vault: { slug, name, kind } prop
    app.get(format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri={redirect_uri}&scope=mcp&code_challenge={challenge}&code_challenge_method=S256&resource={kantor_resource}"
    ))
    .acting_as(&user)
    .await
    .assert_ok()
    .assert_inertia()
    .component("OAuth/Authorize")
    .equals("vault.slug", "kantor")
    .equals("vault.name", "Kantor")
    .equals("vault.kind", "work");

    // 5. Approve consent for kantor
    let approve = app
        .post("/oauth/authorize")
        .acting_as(&user)
        .form([
            ("client_id", client_id.as_str()),
            ("redirect_uri", redirect_uri),
            ("decision", "approve"),
            ("scope", "mcp"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("resource", kantor_resource),
        ])
        .await;
    approve.assert_redirect();
    let auth_code = extract_query_param(approve.header("location").unwrap(), "code").expect("code");

    // 6. Exchanging kantor code with personal resource MUST fail with invalid_target
    let mismatch = app
        .post("/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("code", auth_code.as_str()),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
            ("resource", personal_resource),
        ])
        .await;
    mismatch.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(mismatch.json()["error"], "invalid_target");

    // 7. Valid exchange for kantor creates ApiToken granted ONLY to kantor
    let token_res = app
        .post("/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("code", auth_code.as_str()),
            ("redirect_uri", redirect_uri),
            ("code_verifier", verifier),
            ("resource", kantor_resource),
        ])
        .await;
    token_res.assert_ok();
    let token_json: Value = token_res.json();
    let access_1 = token_json["access_token"].as_str().unwrap().to_string();
    let refresh_1 = token_json["refresh_token"].as_str().unwrap().to_string();

    let stored_token = ApiToken::first_where(ApiToken::token_hash.eq(ApiToken::hash_token(&access_1)))
        .await?
        .expect("minted token");
    let granted = stored_token.vaults().await?;
    assert_eq!(granted.len(), 1);
    assert_eq!(granted[0].id, vault_b.id);

    // Access token works on kantor, 404 on personal
    let kantor_init = app
        .post("/api/v/kantor/mcp")
        .token(&access_1)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }))
        .await;
    kantor_init.assert_ok();
    assert_eq!(
        kantor_init.json()["result"]["serverInfo"]["name"],
        "second-brain:kantor"
    );

    app.post("/api/v/personal/mcp")
        .token(&access_1)
        .json(json!({ "jsonrpc": "2.0", "id": 2, "method": "ping", "params": {} }))
        .await
        .assert_not_found();

    // 8. Refresh token CANNOT switch vault to personal
    let refresh_mismatch = app
        .post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("refresh_token", refresh_1.as_str()),
            ("resource", personal_resource),
        ])
        .await;
    refresh_mismatch.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(refresh_mismatch.json()["error"], "invalid_target");

    // 9. Valid refresh keeps grant pinned exclusively to kantor
    let refresh_ok = app
        .post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("refresh_token", refresh_1.as_str()),
            ("resource", kantor_resource),
        ])
        .await;
    refresh_ok.assert_ok();
    let access_2 = refresh_ok.json()["access_token"].as_str().unwrap().to_string();

    app.post("/api/v/kantor/mcp")
        .token(&access_2)
        .json(json!({ "jsonrpc": "2.0", "id": 3, "method": "ping", "params": {} }))
        .await
        .assert_ok();
    app.post("/api/v/personal/mcp")
        .token(&access_2)
        .json(json!({ "jsonrpc": "2.0", "id": 4, "method": "ping", "params": {} }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = oauth_configured_vault_app)]
async fn api_tokens_ui_and_telegram_prefix_routing_work_for_multi_vault(app: Application) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let owner = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    let personal = provision_vault(
        ProvisionVaultRequest {
            user_id: owner.id,
            name: "Personal",
            slug: Some("personal"),
            kind: "personal",
            is_default: true,
            notify_telegram: true,
        },
        &cfg,
    )
    .await?;
    let mut kantor = provision_vault(
        ProvisionVaultRequest {
            user_id: owner.id,
            name: "Kantor",
            slug: Some("kantor"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;
    update!(kantor {
        settings: json!({ "telegram_prefix": "/k" }),
    })
    .await?;

    let mut archived_vault = provision_vault(
        ProvisionVaultRequest {
            user_id: owner.id,
            name: "Archived",
            slug: Some("archived-box"),
            kind: "freelance",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;
    let archived_ts = laravel::now().timestamp();
    update!(archived_vault {
        archived_at: Some(archived_ts),
    })
    .await?;

    let other_vault = provision_vault(
        ProvisionVaultRequest {
            user_id: other_user.id,
            name: "Other User",
            slug: Some("other-user"),
            kind: "personal",
            is_default: true,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    // 1. ApiTokens/Index rejects archived or foreign vault_ids
    app.post("/api-tokens")
        .acting_as(&owner)
        .json(json!({ "name": "Bad", "abilities": ["mcp"], "vault_ids": [archived_vault.id] }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["vault_ids"]);

    app.post("/api-tokens")
        .acting_as(&owner)
        .json(json!({ "name": "Bad", "abilities": ["mcp"], "vault_ids": [other_vault.id] }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["vault_ids"]);

    // 2. Create token with multi-vault grant (`vault_ids`) and verify index props
    let created = app
        .post("/api-tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "Dual Token",
            "abilities": ["mcp", "capture"],
            "vault_ids": [personal.id, kantor.id]
        }))
        .follow_redirects()
        .await;
    created
        .assert_ok()
        .assert_inertia()
        .component("ApiTokens/Index")
        .has_count("vaults", 2)
        .has_count("tokens", 1)
        .has_count("tokens.0.vaults", 2);

    // Also supports `vault_id` compatibility field
    app.post("/api-tokens")
        .acting_as(&owner)
        .json(json!({
            "name": "Compat Single",
            "abilities": ["capture"],
            "vault_id": kantor.id
        }))
        .await
        .assert_redirect();

    // 3. Telegram prefix routing: `/k <text>` -> kantor (prefix stripped), `/keep calm` & plain text -> personal
    let _queue = laravel::queue::fake();
    let ctx_personal = app::testing::vault_context_for(&personal)?;
    let ctx_kantor = app::testing::vault_context_for(&kantor)?;

    let kantor_tg = app
        .post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "tg-multi-vault-secret")
        .json(json!({
            "message": {
                "message_id": 701,
                "chat": { "id": 555666 },
                "text": "/k Review architecture RFC"
            }
        }))
        .await;
    kantor_tg.assert_created();
    let kantor_path = kantor_tg.json()["path"].as_str().unwrap().to_string();
    let kantor_note = ctx_kantor.fs().read_file(&kantor_path)?;
    assert!(kantor_note.contains("Review architecture RFC"));
    assert!(!kantor_note.contains("/k "));
    assert!(ctx_personal.fs().read_file(&kantor_path).is_err());

    let false_prefix_tg = app
        .post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "tg-multi-vault-secret")
        .json(json!({
            "message": {
                "message_id": 702,
                "chat": { "id": 555666 },
                "text": "/keep calm and ship"
            }
        }))
        .await;
    false_prefix_tg.assert_created();
    let personal_path = false_prefix_tg.json()["path"].as_str().unwrap().to_string();
    let personal_note = ctx_personal.fs().read_file(&personal_path)?;
    assert!(personal_note.contains("/keep calm and ship"));
    assert!(ctx_kantor.fs().read_file(&personal_path).is_err());

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn legacy_jobs_deserialize_without_vault_id_and_scheduled_jobs_process_all_vaults(
    app: Application,
) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    // 1. Legacy queued JSON payloads without `vault_id` deserialize with sentinel 0
    let legacy_index: IndexNote = serde_json::from_str(r#"{"path":"02_wiki/doc.md"}"#)?;
    assert_eq!(legacy_index.vault_id, 0);
    let legacy_remove: RemoveNote = serde_json::from_str(r#"{"path":"02_wiki/doc.md"}"#)?;
    assert_eq!(legacy_remove.vault_id, 0);
    let legacy_rebuild: RebuildIndex = serde_json::from_str(r#"{"force":true}"#)?;
    assert_eq!(legacy_rebuild.vault_id, 0);
    assert!(legacy_rebuild.force);
    let legacy_synth: SynthesizeInbox = serde_json::from_str(r#"{}"#)?;
    assert_eq!(legacy_synth.vault_id, 0);
    assert_eq!(legacy_synth.trigger, "schedule");
    let legacy_review: GenerateWeeklyReview = serde_json::from_str(r#"{"trigger":"manual"}"#)?;
    assert_eq!(legacy_review.vault_id, 0);
    assert_eq!(legacy_review.trigger, "manual");

    let personal = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Personal",
            slug: Some("personal"),
            kind: "personal",
            is_default: true,
            notify_telegram: true,
        },
        &cfg,
    )
    .await?;
    let kantor = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Kantor",
            slug: Some("kantor"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    let ctx_p = app::testing::vault_context_for(&personal)?;
    let ctx_k = app::testing::vault_context_for(&kantor)?;

    ctx_p.fs().write_atomic(
        "02_wiki/doc.md",
        "---\ntitle: Personal Doc\n---\nPersonalBodyAlpha\n",
        true,
    )?;
    ctx_k
        .fs()
        .write_atomic("02_wiki/doc.md", "---\ntitle: Kantor Doc\n---\nKantorBodyBeta\n", true)?;

    // Legacy IndexNote (vault_id = 0) routes to default (personal) only
    app.job(legacy_index).await.assert_succeeded();
    assert!(
        scope::notes(&ctx_p)
            .filter(Note::path.eq("02_wiki/doc.md"))
            .first()
            .await?
            .is_some()
    );
    assert!(
        scope::notes(&ctx_k)
            .filter(Note::path.eq("02_wiki/doc.md"))
            .first()
            .await?
            .is_none()
    );

    // Explicit vault_id targets kantor
    app.job(IndexNote {
        vault_id: kantor.id,
        path: "02_wiki/doc.md".to_string(),
    })
    .await
    .assert_succeeded();
    assert!(
        scope::notes(&ctx_k)
            .filter(Note::path.eq("02_wiki/doc.md"))
            .first()
            .await?
            .is_some()
    );

    // Explicit RemoveNote targets kantor without touching personal
    app.job(RemoveNote {
        vault_id: kantor.id,
        path: "02_wiki/doc.md".to_string(),
    })
    .await
    .assert_succeeded();
    assert!(
        scope::notes(&ctx_k)
            .filter(Note::path.eq("02_wiki/doc.md"))
            .first()
            .await?
            .is_none()
    );
    assert!(
        scope::notes(&ctx_p)
            .filter(Note::path.eq("02_wiki/doc.md"))
            .first()
            .await?
            .is_some()
    );

    // Capture in kantor dispatches NoteWritten/IndexNote with kantor.id
    {
        let q = queue::fake();
        let cap = capture_text(&ctx_k, "Kantor Capture", "Queued for kantor", &[]).await?;
        q.assert_pushed_where::<IndexNote>(|job| job.vault_id == kantor.id && job.path == cap.path);
    }

    // Scheduled SynthesizeInbox & GenerateWeeklyReview with vault_id = 0 loop ALL active vaults
    ctx_p.fs().write_atomic(
        "00_raw/inbox/2026-12-14-personal-item.md",
        "---\ntitle: Personal Inbox\ntags:\n  - personal\n---\nPersonal insight.\n",
        true,
    )?;
    ctx_k.fs().write_atomic(
        "00_raw/inbox/2026-12-14-kantor-item.md",
        "---\ntitle: Kantor Inbox\ntags:\n  - work\n---\nKantor insight.\n",
        true,
    )?;
    index_full_vault(&ctx_p, false).await?;
    index_full_vault(&ctx_k, false).await?;

    SynthesizeInbox {
        vault_id: 0,
        trigger: "schedule".to_string(),
    }
    .handle()
    .await?;

    assert!(ctx_p.fs().read_file("02_wiki/personal-inbox.md").is_ok());
    assert!(ctx_k.fs().read_file("02_wiki/kantor-inbox.md").is_ok());

    let synth_runs = AutomationRun::query()
        .filter(AutomationRun::name.eq("inbox:synthesize") & AutomationRun::trigger.eq(AutomationTrigger::Schedule))
        .get()
        .await?;
    assert_eq!(synth_runs.len(), 2);
    assert!(synth_runs.iter().any(|r| r.vault_id == Some(personal.id)));
    assert!(synth_runs.iter().any(|r| r.vault_id == Some(kantor.id)));

    GenerateWeeklyReview {
        vault_id: 0,
        trigger: "schedule".to_string(),
    }
    .handle()
    .await?;

    let weekly_path = periodic_note_path(PeriodType::Weekly, laravel::now().date());
    assert!(ctx_p.fs().read_file(weekly_path.as_str()).is_ok());
    assert!(ctx_k.fs().read_file(weekly_path.as_str()).is_ok());

    let review_runs = AutomationRun::query()
        .filter(AutomationRun::name.eq("review:weekly") & AutomationRun::trigger.eq(AutomationTrigger::Schedule))
        .get()
        .await?;
    assert_eq!(review_runs.len(), 2);
    assert!(review_runs.iter().any(|r| r.vault_id == Some(personal.id)));
    assert!(review_runs.iter().any(|r| r.vault_id == Some(kantor.id)));

    Ok(())
}

fn telegram_multi_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("TELEGRAM_BOT_TOKEN", "test-bot-token")
        .with_env("TELEGRAM_ALLOWED_CHAT_ID", "99887766")
        .create()
}

#[laravel::test(app = telegram_multi_vault_app)]
async fn console_vault_lifecycle_token_grants_and_error_isolation_work(app: Application) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let owner = User::factory().create().await?;
    let other_user = User::factory().create().await?;

    // 1. vault:adopt registers an existing directory without writing any files
    std::fs::create_dir_all(cfg.vaults_root.join("personal/02_wiki"))?;
    std::fs::write(
        cfg.vaults_root.join("personal/02_wiki/existing.md"),
        "---\ntitle: Existing Personal\n---\nPersonalKeyword123\n",
    )?;

    app.command("vault:adopt --slug personal --path personal --kind personal --default --notify-telegram")
        .await
        .assert_successful()
        .assert_error_output_contains("Adopted vault");

    assert!(!cfg.vaults_root.join("personal/AGENTS.md").exists());
    assert!(!cfg.vaults_root.join("personal/README.md").exists());

    // 2. vault:create scaffolds a new work vault
    app.command("vault:create --name \"Kantor Ops\" --slug kantor --kind work")
        .await
        .assert_successful()
        .assert_output_contains("/api/v/kantor/mcp")
        .assert_error_output_contains("Created vault");

    let personal = VaultRecord::find_by_slug("personal").await?.expect("personal");
    let kantor = VaultRecord::find_by_slug("kantor").await?.expect("kantor");
    assert!(personal.is_default);
    assert!(personal.notify_telegram);
    assert!(!kantor.is_default);
    assert!(!kantor.notify_telegram);

    // 3. vault:list prints table with expected columns and rows
    app.command("vault:list")
        .await
        .assert_successful()
        .assert_output_contains("slug")
        .assert_output_contains("root_path")
        .assert_output_contains("notify_telegram")
        .assert_output_contains("archived_at")
        .assert_output_contains("personal")
        .assert_output_contains("kantor");

    // 4. token:create --vault validation & repeatable/comma-separated grants
    let foreign_vault = provision_vault(
        ProvisionVaultRequest {
            user_id: other_user.id,
            name: "Foreign",
            slug: Some("foreign"),
            kind: "personal",
            is_default: true,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    let archived_by_owner = provision_vault(
        ProvisionVaultRequest {
            user_id: owner.id,
            name: "Old Freelance",
            slug: Some("old-freelance"),
            kind: "freelance",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;
    app.command("vault:archive --slug old-freelance")
        .await
        .assert_successful();

    // Missing, archived, and unowned slugs must fail
    app.command(&format!(
        "token:create --email={} --name=bad1 --abilities=mcp --vault=missing-slug",
        owner.email
    ))
    .await
    .assert_failed();
    app.command(&format!(
        "token:create --email={} --name=bad2 --abilities=mcp --vault=old-freelance",
        owner.email
    ))
    .await
    .assert_failed();
    app.command(&format!(
        "token:create --email={} --name=bad3 --abilities=mcp --vault={}",
        owner.email, foreign_vault.slug
    ))
    .await
    .assert_failed();

    // Repeatable + comma-separated --vault grants both personal and kantor
    let multi_cmd = app
        .command(&format!(
            "token:create --email={} --name=multi --abilities=mcp,capture --vault=personal,kantor --vault=personal",
            owner.email
        ))
        .await;
    multi_cmd.assert_successful();
    let multi_plain = multi_cmd.output().trim().to_string();
    let stored = ApiToken::first_where(ApiToken::token_hash.eq(ApiToken::hash_token(&multi_plain)))
        .await?
        .expect("token created");
    let granted_slugs: Vec<String> = stored.vaults().await?.into_iter().map(|v| v.slug).collect();
    assert_eq!(granted_slugs, vec!["personal".to_string(), "kantor".to_string()]);

    // 5. vault:index --vault <slug> vs all active vaults, and vault:search --vault <slug>
    std::fs::write(
        cfg.vaults_root.join("kantor/02_wiki/kantor-only.md"),
        "---\ntitle: Kantor Only\n---\nKantorKeyword789\n",
    )?;
    app.command("vault:index --vault personal")
        .await
        .assert_successful()
        .assert_output_contains("[personal] Indexed: 1");

    let ctx_p = app::testing::vault_context_for(&personal)?;
    let ctx_k = app::testing::vault_context_for(&kantor)?;
    assert!(
        scope::notes(&ctx_k)
            .filter(Note::path.eq("02_wiki/kantor-only.md"))
            .first()
            .await?
            .is_none()
    );

    // Without --vault indexes all active vaults (skipping archived old-freelance)
    app.command("vault:index")
        .await
        .assert_successful()
        .assert_output_contains("[personal]")
        .assert_output_contains("[kantor]");

    app.command("vault:search KantorKeyword789 --mode text --vault personal")
        .await
        .assert_successful()
        .assert_output_missing("kantor-only.md");
    app.command("vault:search KantorKeyword789 --mode text --vault kantor")
        .await
        .assert_successful()
        .assert_output_contains("kantor-only.md");

    // 6. reminder:send without --vault only sends for notify_telegram == true (personal only)
    {
        let http = client::fake()
            .with(
                "api.telegram.org/*",
                json!({ "ok": true, "result": { "message_id": 1 } }),
            )
            .prevent_stray_requests();

        app.command("reminder:send --manual")
            .await
            .assert_successful()
            .assert_output_contains("[personal]")
            .assert_output_missing("[kantor]");

        http.assert_sent_count(1);
    }

    // reminder:send --vault kantor explicitly sends for kantor even with notify_telegram == false
    {
        let http = client::fake()
            .with(
                "api.telegram.org/*",
                json!({ "ok": true, "result": { "message_id": 2 } }),
            )
            .prevent_stray_requests();

        app.command("reminder:send --manual --vault kantor")
            .await
            .assert_successful()
            .assert_output_contains("[kantor]");

        http.assert_sent_count(1);
    }

    // 7. Error isolation: break foreign vault's directory on disk, verify vault:index still processes personal & kantor and exits 1
    std::fs::remove_dir_all(cfg.vaults_root.join(&foreign_vault.root_path))?;
    std::fs::write(
        cfg.vaults_root.join("personal/02_wiki/after-break.md"),
        "---\ntitle: After Break\n---\nStill indexed!\n",
    )?;
    app.command("vault:index")
        .await
        .assert_failed()
        .assert_output_contains("[personal] Indexed: 1")
        .assert_error_output_contains("[foreign]");

    assert!(
        scope::notes(&ctx_p)
            .filter(Note::path.eq("02_wiki/after-break.md"))
            .first()
            .await?
            .is_some()
    );

    // 8. vault:archive rejects default and sole active vault, archives non-default preserving files
    app.command("vault:archive --slug personal")
        .await
        .assert_failed()
        .assert_error_output_contains("default");

    app.command("vault:archive --slug kantor").await.assert_successful();
    assert!(cfg.vaults_root.join("kantor/AGENTS.md").exists());
    assert!(VaultRecord::find_by_slug("kantor").await?.is_none());

    let mut personal_mut = personal.clone();
    update!(personal_mut { is_default: false }).await?;
    app.command("vault:archive --slug personal")
        .await
        .assert_failed()
        .assert_error_output_contains("only active vault");

    let _ = archived_by_owner;
    Ok(())
}

fn subdomain_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("APP_URL", "https://brain.example.com")
        .with_env("VAULT_HOST_SUFFIX", "-brain.example.com")
        .create()
}

fn pkce_pair(seed: &str) -> (String, String) {
    let verifier = format!("verifier_{seed}_abcdefghijklmnopqrstuvwxyz0123456789");
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

#[laravel::test(app = subdomain_vault_app)]
async fn host_subdomain_routing_oauth_isolation_and_dynamic_vaults(app: Application) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    // 1. Unit checks on host normalization and custom host validation
    assert_eq!(
        normalize_host("Kantor-Brain.Example.COM:443."),
        Some("kantor-brain.example.com".into())
    );
    assert_eq!(normalize_host("[::1]:8000"), Some("::1".into()));
    assert_eq!(normalize_host("bad/host"), None);
    assert!(validate_custom_host("https://work.example.com", Some("brain.example.com")).is_err());
    assert!(validate_custom_host("work.example.com:8080", Some("brain.example.com")).is_err());
    assert!(validate_custom_host("127.0.0.1", Some("brain.example.com")).is_err());
    assert!(validate_custom_host("brain.example.com", Some("brain.example.com")).is_err());
    assert_eq!(
        validate_custom_host("Work-Docs.Example.COM", Some("brain.example.com"))?,
        "work-docs.example.com"
    );

    // 2. Provision two vaults with arbitrary non-hardcoded names
    let vault_alpha = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Alpha Space",
            slug: Some("alpha"),
            kind: "personal",
            is_default: true,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;
    let vault_beta = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Beta Corp",
            slug: Some("beta"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    let ctx_alpha = app::testing::vault_context_for(&vault_alpha)?;
    let ctx_beta = app::testing::vault_context_for(&vault_beta)?;
    capture_text(&ctx_alpha, "Alpha Secret", "ALPHA_ONLY_TOKEN", &[]).await?;
    capture_text(&ctx_beta, "Beta Secret", "BETA_ONLY_TOKEN", &[]).await?;

    // 3. Discovery matrix: matched subdomains -> 200, primary root PRM -> 404, unknown/wildcard -> 404
    for (host, expected_origin) in [
        ("alpha-brain.example.com", "https://alpha-brain.example.com"),
        ("beta-brain.example.com", "https://beta-brain.example.com"),
    ] {
        let prm = app
            .get(format!("http://{host}/.well-known/oauth-protected-resource"))
            .header("x-forwarded-proto", "https")
            .await;
        prm.assert_ok();
        let prm_json: Value = prm.json();
        assert_eq!(prm_json["resource"], format!("{expected_origin}/api/mcp"));
        assert_eq!(prm_json["authorization_servers"], json!([expected_origin]));

        let as_meta = app
            .get(format!("http://{host}/.well-known/oauth-authorization-server"))
            .header("x-forwarded-proto", "https")
            .await;
        as_meta.assert_ok();
        assert_eq!(as_meta.json()["issuer"], expected_origin);
        assert_eq!(
            as_meta.json()["authorization_endpoint"],
            format!("{expected_origin}/oauth/authorize")
        );
    }

    // Primary host keeps PR #20 behavior (root PRM 404)
    app.get("http://brain.example.com/.well-known/oauth-protected-resource")
        .header("x-forwarded-proto", "https")
        .await
        .assert_not_found();

    // Unknown/wildcard subdomains fail closed with 404 on every surface
    for bad_url in [
        "http://ghost-brain.example.com/.well-known/oauth-protected-resource",
        "http://random.example.com/.well-known/oauth-authorization-server",
        "http://random.example.com/login",
    ] {
        app.get(bad_url)
            .header("x-forwarded-proto", "https")
            .await
            .assert_not_found();
    }
    app.post("http://ghost-brain.example.com/api/mcp")
        .header("x-forwarded-proto", "https")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_not_found();

    // 4. Web UI surface restriction on subdomains
    let root_redirect = app
        .get("http://beta-brain.example.com/")
        .header("x-forwarded-proto", "https")
        .await;
    root_redirect.assert_status(StatusCode::FOUND);
    assert_eq!(
        root_redirect.header("location"),
        Some("https://brain.example.com/v/beta/dashboard")
    );
    app.get("http://beta-brain.example.com/v/alpha/notes")
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .await
        .assert_not_found();
    app.get("http://beta-brain.example.com/vaults")
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .await
        .assert_not_found();
    app.get("http://beta-brain.example.com/api-tokens")
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .await
        .assert_not_found();

    // 5. Bearer token isolation via subdomain /api/mcp (never falls back to single-grant of another vault)
    let (plain_alpha, hash_alpha) = ApiToken::generate_token();
    let tok_alpha = create!(ApiToken {
        user_id: user.id,
        name: "alpha-only",
        token_hash: &hash_alpha,
        abilities: json!(["mcp"]),
    })
    .await?;
    ApiTokenVault::grant(tok_alpha.id, vault_alpha.id, None).await?;

    let (plain_beta, hash_beta) = ApiToken::generate_token();
    let tok_beta = create!(ApiToken {
        user_id: user.id,
        name: "beta-only",
        token_hash: &hash_beta,
        abilities: json!(["mcp"]),
    })
    .await?;
    ApiTokenVault::grant(tok_beta.id, vault_beta.id, None).await?;

    app.post("http://beta-brain.example.com/api/mcp")
        .header("x-forwarded-proto", "https")
        .token(&plain_alpha)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_not_found();

    app.post("http://beta-brain.example.com/api/v/alpha/mcp")
        .header("x-forwarded-proto", "https")
        .token(&plain_alpha)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_not_found();

    let beta_init = app
        .post("http://beta-brain.example.com/api/mcp")
        .header("x-forwarded-proto", "https")
        .token(&plain_beta)
        .json(
            json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
        )
        .await;
    beta_init.assert_ok();
    assert_eq!(beta_init.json()["result"]["serverInfo"]["name"], "second-brain:beta");

    let unauth_beta = app
        .post("http://beta-brain.example.com/api/mcp")
        .header("x-forwarded-proto", "https")
        .json(json!({ "jsonrpc": "2.0", "id": 3, "method": "ping" }))
        .await;
    unauth_beta
        .assert_status(StatusCode::UNAUTHORIZED)
        .assert_header_contains(
            "www-authenticate",
            "resource_metadata=\"https://beta-brain.example.com/.well-known/oauth-protected-resource\"",
        );

    // 6. Full OAuth 2.1 PKCE flow on separate subdomains with separate OAuth clients
    let redirect_uri = "https://oauth-redirect.googleusercontent.com/r/gemini";
    let (cid_alpha, sec_alpha_pair) = OAuthClient::generate_credentials(true);
    let (sec_alpha, sec_alpha_hash) = sec_alpha_pair.unwrap();
    create!(OAuthClient {
        user_id: user.id,
        name: "Gemini Alpha",
        client_id: &cid_alpha,
        client_secret_hash: Some(sec_alpha_hash.as_str()),
        redirect_uris: json!([redirect_uri]),
        is_dynamic: false,
    })
    .await?;

    let (cid_beta, sec_beta_pair) = OAuthClient::generate_credentials(true);
    let (sec_beta, sec_beta_hash) = sec_beta_pair.unwrap();
    create!(OAuthClient {
        user_id: user.id,
        name: "Gemini Beta",
        client_id: &cid_beta,
        client_secret_hash: Some(sec_beta_hash.as_str()),
        redirect_uris: json!([redirect_uri]),
        is_dynamic: false,
    })
    .await?;

    let (verifier_a, challenge_a) = pkce_pair("alpha");
    let (verifier_b, challenge_b) = pkce_pair("beta");

    // Cross-vault resource rejected on beta-brain consent screen
    let cross_res = app
        .post("http://beta-brain.example.com/oauth/authorize")
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .form(json!({
            "client_id": cid_beta,
            "redirect_uri": redirect_uri,
            "decision": "approve",
            "scope": "mcp",
            "code_challenge": challenge_b,
            "code_challenge_method": "S256",
            "resource": "https://beta-brain.example.com/api/v/alpha/mcp"
        }))
        .await;
    cross_res.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(cross_res.json()["error"], "invalid_target");

    // Approve alpha on alpha-brain and beta on beta-brain
    let approve_a = app
        .post("http://alpha-brain.example.com/oauth/authorize")
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .form(json!({
            "client_id": cid_alpha,
            "redirect_uri": redirect_uri,
            "decision": "approve",
            "scope": "mcp",
            "code_challenge": challenge_a,
            "code_challenge_method": "S256",
            "resource": "https://alpha-brain.example.com/api/mcp"
        }))
        .await;
    approve_a.assert_status(StatusCode::FOUND);
    let code_a = approve_a
        .header("location")
        .unwrap()
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();

    // Redeeming alpha's auth code on beta-brain (even WITHOUT resource param) must fail
    let cross_redeem = app
        .post("http://beta-brain.example.com/oauth/token")
        .header("x-forwarded-proto", "https")
        .form(json!({
            "grant_type": "authorization_code",
            "code": code_a,
            "redirect_uri": redirect_uri,
            "client_id": cid_alpha,
            "client_secret": sec_alpha,
            "code_verifier": verifier_a
        }))
        .await;
    cross_redeem.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(cross_redeem.json()["error"], "invalid_target");

    // Redeeming alpha's code on alpha-brain succeeds and binds to alpha
    let redeem_a = app
        .post("http://alpha-brain.example.com/oauth/token")
        .header("x-forwarded-proto", "https")
        .form(json!({
            "grant_type": "authorization_code",
            "code": code_a,
            "redirect_uri": redirect_uri,
            "client_id": cid_alpha,
            "client_secret": sec_alpha,
            "code_verifier": verifier_a,
            "resource": "https://alpha-brain.example.com/api/mcp"
        }))
        .await;
    redeem_a.assert_ok();
    let refresh_a = redeem_a.json()["refresh_token"].as_str().unwrap().to_string();

    // Refreshing alpha's token on beta-brain (even WITHOUT resource param) must fail
    let cross_refresh = app
        .post("http://beta-brain.example.com/oauth/token")
        .header("x-forwarded-proto", "https")
        .form(json!({
            "grant_type": "refresh_token",
            "refresh_token": refresh_a,
            "client_id": cid_alpha,
            "client_secret": sec_alpha
        }))
        .await;
    cross_refresh.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(cross_refresh.json()["error"], "invalid_target");

    // Approve & redeem beta on beta-brain
    let approve_b = app
        .post("http://beta-brain.example.com/oauth/authorize")
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .form(json!({
            "client_id": cid_beta,
            "redirect_uri": redirect_uri,
            "decision": "approve",
            "scope": "mcp",
            "code_challenge": challenge_b,
            "code_challenge_method": "S256"
        }))
        .await;
    approve_b.assert_status(StatusCode::FOUND);
    let code_b = approve_b
        .header("location")
        .unwrap()
        .split("code=")
        .nth(1)
        .unwrap()
        .split('&')
        .next()
        .unwrap()
        .to_string();
    let redeem_b = app
        .post("http://beta-brain.example.com/oauth/token")
        .header("x-forwarded-proto", "https")
        .form(json!({
            "grant_type": "authorization_code",
            "code": code_b,
            "redirect_uri": redirect_uri,
            "client_id": cid_beta,
            "client_secret": sec_beta,
            "code_verifier": verifier_b
        }))
        .await;
    redeem_b.assert_ok();
    let access_b = redeem_b.json()["access_token"].as_str().unwrap().to_string();
    let search_b = app
        .post("http://beta-brain.example.com/api/mcp")
        .header("x-forwarded-proto", "https")
        .token(&access_b)
        .json(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": { "name": "simple_search", "arguments": { "query": "BETA_ONLY_TOKEN" } }
        }))
        .await;
    search_b.assert_ok();
    assert!(search_b.text().contains("Beta Secret"));

    // 7. Dynamically created 3rd vault works immediately with zero restart, plus custom_host override validation
    let create_gamma = app
        .post("http://brain.example.com/vaults")
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .form(json!({
            "name": "Gamma Lab",
            "slug": "gamma",
            "kind": "freelance",
            "is_default": false,
            "notify_telegram": false
        }))
        .await;
    create_gamma.assert_redirect();

    let gamma_prm = app
        .get("http://gamma-brain.example.com/.well-known/oauth-protected-resource")
        .header("x-forwarded-proto", "https")
        .await;
    gamma_prm.assert_ok();
    assert_eq!(gamma_prm.json()["resource"], "https://gamma-brain.example.com/api/mcp");

    let gamma = VaultRecord::find_by_slug("gamma").await?.unwrap();
    // Duplicate/primary/invalid custom_host rejected (422)
    app.put(format!("http://brain.example.com/vaults/{}", gamma.id))
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .header("accept", "application/json")
        .json(json!({
            "name": "Gamma Lab",
            "is_default": false,
            "notify_telegram": false,
            "custom_host": "brain.example.com"
        }))
        .await
        .assert_unprocessable();

    // Valid custom_host works immediately
    app.put(format!("http://brain.example.com/vaults/{}", gamma.id))
        .acting_as(&user)
        .header("x-forwarded-proto", "https")
        .form(json!({
            "name": "Gamma Lab",
            "is_default": false,
            "notify_telegram": false,
            "custom_host": "gamma-custom.example.com"
        }))
        .await
        .assert_redirect();

    let custom_prm = app
        .get("http://gamma-custom.example.com/.well-known/oauth-protected-resource")
        .header("x-forwarded-proto", "https")
        .await;
    custom_prm.assert_ok();
    assert_eq!(
        custom_prm.json()["resource"],
        "https://gamma-custom.example.com/api/mcp"
    );

    Ok(())
}

fn production_test_database_url() -> String {
    let base = std::env::var("DATABASE_URL")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| {
            [".env.testing", ".env"].into_iter().find_map(|file| {
                let path = format!("{}/{file}", env!("CARGO_MANIFEST_DIR"));
                std::fs::read_to_string(path).ok().and_then(|content| {
                    content.lines().find_map(|line| {
                        let trimmed = line.trim();
                        if trimmed.starts_with('#') {
                            return None;
                        }
                        trimmed
                            .strip_prefix("DATABASE_URL=")
                            .map(|v| v.trim().trim_matches('"').trim_matches('\'').to_string())
                            .filter(|v| !v.is_empty())
                    })
                })
            })
        })
        .expect("DATABASE_URL must be configured for production TrustHosts test");

    let (before_query, query) = match base.split_once('?') {
        Some((b, q)) => (b, Some(q)),
        None => (base.as_str(), None),
    };
    let (prefix, db_name) = before_query
        .rsplit_once('/')
        .expect("DATABASE_URL must include a database name");
    assert!(!db_name.is_empty(), "DATABASE_URL database name must not be empty");
    let derived_db = format!("{db_name}_prod_trust_hosts_test");
    assert!(
        derived_db.ends_with("_prod_trust_hosts_test"),
        "refusing to migrate unexpected database"
    );

    match query {
        Some(q) => format!("{prefix}/{derived_db}?{q}"),
        None => format!("{prefix}/{derived_db}"),
    }
}

fn production_subdomain_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let db_url = production_test_database_url();
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_DEBUG", "false"),
            ("APP_URL", "https://brain.example.com"),
            ("BCRYPT_ROUNDS", "4"),
            ("VAULT_HOST_SUFFIX", "-brain.example.com"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "discard"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .with_env("DATABASE_URL", &db_url)
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_services(|app| {
            app.instance(Embedder::fake());
        })
        .create()
}

fn vault_config_with_suffix(suffix: &str) -> VaultConfig {
    VaultConfig {
        host_suffix: suffix.to_string(),
        ..laravel::config().section::<VaultConfig>().clone()
    }
}

#[laravel::test(app = production_subdomain_vault_app)]
async fn production_trust_hosts_allows_vault_subdomains_and_blocks_foreign_hosts(
    app: Application,
) -> laravel::Result<()> {
    app.command("migrate:fresh --force").await.assert_successful();
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    // 1. Unit assertions on vault_trusted_hosts
    assert_eq!(
        vault_trusted_hosts("https://brain.example.com", &vault_config_with_suffix("")),
        None
    );
    assert_eq!(
        vault_trusted_hosts(
            "https://brain.marcellinusyovian.com",
            &vault_config_with_suffix("-brain.marcellinusyovian.com"),
        ),
        Some(vec![
            "brain.marcellinusyovian.com".to_string(),
            "*.brain.marcellinusyovian.com".to_string(),
            "*.marcellinusyovian.com".to_string(),
        ])
    );
    assert_eq!(
        vault_trusted_hosts(
            "https://brain.example.com",
            &vault_config_with_suffix(".brain.example.com"),
        ),
        Some(vec!["brain.example.com".to_string(), "*.brain.example.com".to_string(),])
    );
    assert_eq!(
        vault_trusted_hosts("https://brain.example.com", &vault_config_with_suffix("-brain.com")),
        None
    );

    // 2. Provision two active vaults and vault-scoped MCP API tokens
    let vault_alpha = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Alpha Space",
            slug: Some("alpha"),
            kind: "personal",
            is_default: true,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;
    let vault_beta = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Beta Corp",
            slug: Some("beta"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    let (alpha_token, alpha_hash) = ApiToken::generate_token();
    let tok_alpha = create!(ApiToken {
        user_id: user.id,
        name: "alpha-prod",
        token_hash: &alpha_hash,
        abilities: json!(["mcp"]),
    })
    .await?;
    ApiTokenVault::grant(tok_alpha.id, vault_alpha.id, None).await?;

    let (beta_token, beta_hash) = ApiToken::generate_token();
    let tok_beta = create!(ApiToken {
        user_id: user.id,
        name: "beta-prod",
        token_hash: &beta_hash,
        abilities: json!(["mcp"]),
    })
    .await?;
    ApiTokenVault::grant(tok_beta.id, vault_beta.id, None).await?;

    // 3. HTTP assertions under APP_ENV=production
    let alpha_prm = app
        .get("http://alpha-brain.example.com/.well-known/oauth-protected-resource")
        .header("x-forwarded-proto", "https")
        .await;
    alpha_prm.assert_ok();
    let alpha_prm_json: Value = alpha_prm.json();
    assert_eq!(alpha_prm_json["resource"], "https://alpha-brain.example.com/api/mcp");
    assert_eq!(
        alpha_prm_json["authorization_servers"],
        json!(["https://alpha-brain.example.com"])
    );

    let alpha_root = app
        .get("http://alpha-brain.example.com/")
        .header("x-forwarded-proto", "https")
        .await;
    alpha_root.assert_status(StatusCode::FOUND);
    assert_eq!(
        alpha_root.header("location"),
        Some("https://brain.example.com/v/alpha/dashboard")
    );

    app.get("http://brain.example.com/.well-known/oauth-protected-resource")
        .header("x-forwarded-proto", "https")
        .await
        .assert_not_found();

    app.get("http://ghost-brain.example.com/.well-known/oauth-protected-resource")
        .header("x-forwarded-proto", "https")
        .await
        .assert_not_found();

    app.get("http://random-check.example.com/login")
        .header("x-forwarded-proto", "https")
        .await
        .assert_not_found();

    app.get("http://evil.other-domain.test/login")
        .header("x-forwarded-proto", "https")
        .await
        .assert_bad_request();

    app.post("http://beta-brain.example.com/api/mcp")
        .header("x-forwarded-proto", "https")
        .token(&alpha_token)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_not_found();

    let beta_init = app
        .post("http://beta-brain.example.com/api/mcp")
        .header("x-forwarded-proto", "https")
        .token(&beta_token)
        .json(
            json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }),
        )
        .await;
    beta_init.assert_ok();
    assert_eq!(beta_init.json()["result"]["serverInfo"]["name"], "second-brain:beta");

    let up = app.get("http://127.0.0.1:8000/up").await;
    up.assert_ok();

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn mcp_recall_context_and_lint_vault_enforce_cross_vault_http_isolation(app: Application) -> laravel::Result<()> {
    let (cfg, _guard) = vaults_guard();
    let user = User::factory().create().await?;

    let personal = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Personal",
            slug: Some("personal"),
            kind: "personal",
            is_default: true,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;
    let kantor = provision_vault(
        ProvisionVaultRequest {
            user_id: user.id,
            name: "Kantor",
            slug: Some("kantor"),
            kind: "work",
            is_default: false,
            notify_telegram: false,
        },
        &cfg,
    )
    .await?;

    let (token_personal_plain, token_personal_hash) = ApiToken::generate_token();
    let token_personal = create!(ApiToken {
        user_id: user.id,
        name: "personal-mcp",
        token_hash: &token_personal_hash,
        abilities: json!(["mcp"]),
        last_used_at: None,
        expires_at: None,
    })
    .await?;
    create!(ApiTokenVault {
        api_token_id: token_personal.id,
        vault_id: personal.id,
        abilities: json!(["mcp"]),
    })
    .await?;

    let personal_fs = personal.open_fs(&cfg.vaults_root)?;
    let kantor_fs = kantor.open_fs(&cfg.vaults_root)?;

    personal_fs.write_atomic("ACTIVE_STATE.md", "PersonalOnlyState111\n", true)?;
    personal_fs.write_atomic(
        "00_raw/handoffs/2026-12-27-personal-handoff.md",
        "---\ntitle: Personal Handoff\nkind: handoff\nstatus: active\ntags: [handoff]\n---\nPersonalOnlyTopic111\n",
        true,
    )?;

    kantor_fs.write_atomic("ACTIVE_STATE.md", "KantorSecretState999\n", true)?;
    kantor_fs.write_atomic(
        "00_raw/handoffs/2026-12-27-kantor-secret.md",
        "---\ntitle: Kantor Secret Handoff\nkind: handoff\nstatus: superseded\nexpires_at: \"2020-01-01\"\ntags: [handoff]\n---\nKantorSecretTopic999\n",
        true,
    )?;

    let ctx_personal = app::testing::vault_context_for(&personal)?;
    let ctx_kantor = app::testing::vault_context_for(&kantor)?;
    index_full_vault(&ctx_personal, false).await?;
    index_full_vault(&ctx_kantor, false).await?;

    // 1. POST /api/v/personal/mcp recall_context never leaks Kantor active_state, handoffs, or search hits.
    let recall_res = app
        .post("/api/v/personal/mcp")
        .token(&token_personal_plain)
        .json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": { "name": "recall_context", "arguments": { "topic": "KantorSecretTopic999" } }
        }))
        .await;
    recall_res.assert_ok();
    let recall_text = recall_res.json()["result"]["content"][0]["text"]
        .as_str()
        .expect("recall_context text")
        .to_string();
    let recall_json: Value = serde_json::from_str(&recall_text)?;
    assert!(
        recall_json["active_state"]
            .as_str()
            .unwrap()
            .contains("PersonalOnlyState111")
    );
    assert!(!recall_text.contains("KantorSecretState999"));
    assert!(!recall_text.contains("kantor-secret.md"));
    assert!(recall_json["topic_hits"].as_array().unwrap().is_empty());

    // 2. POST /api/v/personal/mcp lint_vault never leaks Kantor expired or superseded notes.
    let lint_res = app
        .post("/api/v/personal/mcp")
        .token(&token_personal_plain)
        .json(json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": { "name": "lint_vault", "arguments": {} }
        }))
        .await;
    lint_res.assert_ok();
    let lint_text = lint_res.json()["result"]["content"][0]["text"]
        .as_str()
        .expect("lint_vault text")
        .to_string();
    assert!(!lint_text.contains("kantor-secret.md"));

    // 3. Token without Kantor grant receives uniform 404 on /api/v/kantor/mcp.
    app.post("/api/v/kantor/mcp")
        .token(&token_personal_plain)
        .json(json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": { "name": "recall_context", "arguments": {} }
        }))
        .await
        .assert_not_found();

    Ok(())
}
