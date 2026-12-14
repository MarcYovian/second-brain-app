use laravel::Application;
use laravel::config::app::Environment;
use laravel::foundation::ApplicationBuilder;

use crate::config::VaultConfig;
use crate::models::VaultRecord;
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
    VaultContext::resolve_default_legacy(vault_config).await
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
