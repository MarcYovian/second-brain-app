use std::path::Path;

use laravel::Application;
use laravel::config::app::Environment;
use laravel::foundation::ApplicationBuilder;
use laravel::model::create;

use crate::config::VaultConfig;
use crate::models::{User, VaultRecord};
use crate::vault::VaultContext;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .with_services(|app| {
            app.instance(crate::services::Embedder::fake());
            app.search()
                .embed_with(|texts| async move { Ok(crate::services::embedder::fake_embed_texts(texts)) });
        })
        .refresh_database()
}

/// Resolve (or bootstrap in testing) the default `VaultContext` for integration tests.
pub async fn vault_context() -> laravel::Result<VaultContext> {
    assert!(
        matches!(laravel::config().app.env, Environment::Testing),
        "app::testing::vault_context() may only be used in testing environment"
    );
    let cfg = laravel::config();
    let vault_config = cfg.section::<VaultConfig>();

    if let Some(record) = VaultRecord::default_active().await? {
        return Ok(VaultContext::from_record(&record, vec!["*".to_string()], vault_config)?);
    }

    let user = match User::query().order_by(User::id.asc()).first().await? {
        Some(existing) => existing,
        None => User::factory().create().await?,
    };

    std::fs::create_dir_all(&vault_config.vaults_root)?;
    let canonical_root = std::fs::canonicalize(&vault_config.vaults_root)?;
    let root_path = derive_testing_root_path(&canonical_root, &vault_config.path)?;

    let record = match VaultRecord::find_by_slug("personal").await? {
        Some(existing) => existing,
        None => {
            create!(VaultRecord {
                user_id: user.id,
                slug: "personal",
                name: "Personal",
                root_path: &root_path,
                kind: "personal",
                is_default: true,
                notify_telegram: true,
                settings: serde_json::json!({}),
            })
            .await?
        }
    };

    Ok(VaultContext::from_record(&record, vec!["*".to_string()], vault_config)?)
}

fn derive_testing_root_path(canonical_vaults_root: &Path, fallback_path: &Path) -> laravel::Result<String> {
    if let Ok(canonical_fallback) = std::fs::canonicalize(fallback_path)
        && let Ok(rel) = canonical_fallback.strip_prefix(canonical_vaults_root)
    {
        let rel_str = rel.to_string_lossy().replace('\\', "/");
        if !rel_str.is_empty() {
            return Ok(rel_str);
        }
    }

    let personal_dir = canonical_vaults_root.join("personal");
    std::fs::create_dir_all(&personal_dir)?;
    Ok("personal".to_string())
}

/// Construct a `VaultContext` for an explicit `VaultRecord` in integration tests.
pub fn vault_context_for(record: &VaultRecord) -> laravel::Result<VaultContext> {
    assert!(
        matches!(laravel::config().app.env, Environment::Testing),
        "app::testing::vault_context_for() may only be used in testing environment"
    );
    let cfg = laravel::config();
    let vault_config = cfg.section::<VaultConfig>();
    Ok(VaultContext::from_record(record, vec!["*".to_string()], vault_config)?)
}
