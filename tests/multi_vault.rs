use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::Command;

use app::config::VaultConfig;
use app::models::{ApiToken, ApiTokenVault, Note, User, VaultRecord};
use app::vault::{
    ComplexFilter, ProvisionVaultRequest, RESERVED_SLUGS, complex_search, derive_slug, hybrid_search, index_full_vault,
    index_single_note, provision_vault, remove_note, scope, search_by_tag, simple_search, validate_slug,
};
use laravel::db;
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
        .assert_not_found();
    app.get(format!("/notes/{nb_id}/edit"))
        .acting_as(&user)
        .await
        .assert_not_found();
    app.put(format!("/notes/{nb_id}"))
        .acting_as(&user)
        .json(json!({ "content": "hijack" }))
        .await
        .assert_not_found();
    app.delete(format!("/notes/{nb_id}"))
        .acting_as(&user)
        .await
        .assert_not_found();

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
