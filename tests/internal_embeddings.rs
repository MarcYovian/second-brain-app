use app::config::EmbedderSettings;
use app::services::Embedder;
use app::services::embedder::fake_embed_texts;
use laravel::http::client;
use laravel::testing::prelude::*;
use serde_json::json;

fn unconfigured_token_app() -> Application {
    app::testing::configure()
        .with_env("EMBEDDER_INTERNAL_TOKEN", "")
        .create()
}

fn configured_token_app() -> Application {
    app::testing::configure()
        .with_env("EMBEDDER_INTERNAL_TOKEN", "internal-embedder-secret-123")
        .create()
}

fn production_trust_hosts_app() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "production"),
            ("APP_DEBUG", "false"),
            ("APP_URL", "https://brain.example.com"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("EMBEDDER_INTERNAL_TOKEN", "internal-embedder-secret-123"),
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
        .with_services(|app| {
            app.instance(Embedder::fake());
        })
        .create()
}

#[laravel::test(app = unconfigured_token_app)]
async fn internal_embeddings_rejects_requests_when_token_is_not_configured(app: Application) -> laravel::Result<()> {
    let response = app
        .post("/api/internal/embeddings")
        .header("X-Embedder-Token", "anything")
        .json(json!({ "texts": ["hello world"] }))
        .await;

    response
        .assert_forbidden()
        .assert_json(json!({ "message": "Internal embedder token is not configured." }));

    Ok(())
}

#[laravel::test(app = configured_token_app)]
async fn internal_embeddings_rejects_missing_or_wrong_token(app: Application) -> laravel::Result<()> {
    let missing = app
        .post("/api/internal/embeddings")
        .json(json!({ "texts": ["hello world"] }))
        .await;

    missing
        .assert_forbidden()
        .assert_json(json!({ "message": "Invalid internal embedder token." }));

    let wrong = app
        .post("/api/internal/embeddings")
        .header("X-Embedder-Token", "wrong-token")
        .json(json!({ "texts": ["hello world"] }))
        .await;

    wrong
        .assert_forbidden()
        .assert_json(json!({ "message": "Invalid internal embedder token." }));

    Ok(())
}

#[laravel::test(app = configured_token_app)]
async fn internal_embeddings_returns_384_dim_vectors_and_handles_empty_or_oversized_batches(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();
    let _swapped = app.swap(Embedder::fake_with_settings(EmbedderSettings {
        remote_url: Some("http://app.internal/api/internal/embeddings".to_string()),
        ..EmbedderSettings::default()
    }));

    // Empty input returns 200 OK with an empty list.
    let empty_res = app
        .post("/api/internal/embeddings")
        .header("X-Embedder-Token", "internal-embedder-secret-123")
        .json(json!({ "texts": [] }))
        .await;
    empty_res.assert_ok();
    assert_eq!(empty_res.json(), json!({ "embeddings": [] }));

    // Valid batch returns 200 OK with matching 384-dim embeddings and no outbound HTTP loop.
    let texts = vec!["Rust ownership".to_string(), "Postgres pgvector".to_string()];
    let valid_res = app
        .post("/api/internal/embeddings")
        .header("X-Embedder-Token", "internal-embedder-secret-123")
        .json(json!({ "texts": texts }))
        .await;
    valid_res.assert_ok();

    let payload = valid_res.json();
    let embeddings = payload["embeddings"].as_array().expect("embeddings array");
    assert_eq!(embeddings.len(), 2);
    let expected = fake_embed_texts(texts);
    for (idx, item) in embeddings.iter().enumerate() {
        let vec_json = item.as_array().expect("vector array");
        assert_eq!(vec_json.len(), 384);
        let parsed: Vec<f32> = vec_json.iter().map(|v| v.as_f64().expect("float") as f32).collect();
        assert_eq!(parsed.as_slice(), &*expected[idx]);
    }
    http.assert_nothing_sent();

    // Boundary 256 items passes validation.
    let max_texts: Vec<String> = (0..256).map(|i| format!("item-{i}")).collect();
    let max_res = app
        .post("/api/internal/embeddings")
        .header("X-Embedder-Token", "internal-embedder-secret-123")
        .json(json!({ "texts": max_texts }))
        .await;
    max_res.assert_ok().assert_json_count_at("embeddings", 256);

    // Oversized (> 256 items) fails validation with 422 Unprocessable Entity.
    let oversized: Vec<String> = (0..257).map(|i| format!("item-{i}")).collect();
    let invalid_res = app
        .post("/api/internal/embeddings")
        .header("X-Embedder-Token", "internal-embedder-secret-123")
        .json(json!({ "texts": oversized }))
        .await;
    invalid_res.assert_unprocessable().assert_invalid(&["texts"]);

    Ok(())
}

#[laravel::test(app = production_trust_hosts_app)]
async fn internal_embeddings_passes_production_trust_hosts_with_app_url_host_header(
    app: Application,
) -> laravel::Result<()> {
    let rejected = app
        .post("/api/internal/embeddings")
        .header("Host", "app:8000")
        .header("X-Embedder-Token", "internal-embedder-secret-123")
        .json(json!({ "texts": ["hello"] }))
        .await;
    rejected.assert_bad_request();

    let accepted = app
        .post("/api/internal/embeddings")
        .header("Host", "brain.example.com")
        .header("X-Embedder-Token", "internal-embedder-secret-123")
        .json(json!({ "texts": ["hello"] }))
        .await;
    accepted.assert_ok().assert_json_count_at("embeddings", 1);

    Ok(())
}
