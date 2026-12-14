use std::path::PathBuf;

use app::actions::{capture_telegram, capture_text, capture_web_clip};
use app::config::VaultConfig;
use app::jobs::IndexNote;
use app::models::{ApiToken, ApiTokenVault, User};
use app::vault::{Vault, frontmatter_to_json, parse_frontmatter};
use laravel::hash;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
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

fn telegram_configured_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let personal = root.join("personal");
    std::fs::create_dir_all(&personal).expect("create personal vault dir");
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("VAULT_PATH", personal.to_string_lossy().as_ref())
        .with_env("TELEGRAM_WEBHOOK_SECRET", "super-secret-telegram-hook")
        .with_env("TELEGRAM_ALLOWED_CHAT_ID", "123456789")
        .create()
}

fn test_vault() -> (Vault, VaultGuard) {
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let vault = Vault::new(&cfg.path).expect("open isolated vault");
    (vault, VaultGuard(cfg.vaults_root))
}

#[laravel::test]
async fn api_token_helpers_check_hashes_abilities_and_expiry(_app: Application) -> laravel::Result<()> {
    let (plain, hash) = ApiToken::generate_token();
    assert_eq!(plain.len(), 40);
    assert_eq!(hash.len(), 64);
    assert_eq!(ApiToken::hash_token(&plain), hash);

    let user = User::factory().create().await?;
    let active = create!(ApiToken {
        user_id: user.id,
        name: "active",
        token_hash: &hash,
        abilities: json!(["capture"]),
        expires_at: laravel::now().plus(1.hours()).timestamp(),
    })
    .await?;

    assert!(active.has_ability("capture"));
    assert!(!active.has_ability("mcp"));
    assert!(!active.is_expired());

    let (_, expired_hash) = ApiToken::generate_token();
    let expired = create!(ApiToken {
        user_id: user.id,
        name: "expired",
        token_hash: &expired_hash,
        abilities: json!(["*"]),
        expires_at: laravel::now().minus(1.hours()).timestamp(),
    })
    .await?;

    assert!(expired.has_ability("mcp"));
    assert!(expired.has_ability("capture"));
    assert!(expired.is_expired());

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn bearer_guard_enforces_header_only_expiry_and_abilities(app: Application) -> laravel::Result<()> {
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
    assert!(capture_token.last_used_at.is_none());

    let (mcp_plain, mcp_hash) = ApiToken::generate_token();
    let mcp_token = create!(ApiToken {
        user_id: user.id,
        name: "mcp-only",
        token_hash: &mcp_hash,
        abilities: json!(["mcp"]),
    })
    .await?;
    ApiTokenVault::grant(mcp_token.id, ctx.id(), None).await?;

    let (expired_plain, expired_hash) = ApiToken::generate_token();
    create!(ApiToken {
        user_id: user.id,
        name: "expired",
        token_hash: &expired_hash,
        abilities: json!(["*"]),
        expires_at: laravel::now().minus(5.minutes()).timestamp(),
    })
    .await?;

    // Missing Authorization header -> 401
    app.post("/api/v1/captures")
        .json(json!({ "title": "Hello", "text": "Body" }))
        .await
        .assert_unauthorized();

    // Query param token MUST be ignored -> 401
    app.post(format!("/api/v1/captures?token={capture_plain}"))
        .json(json!({ "title": "Hello", "text": "Body" }))
        .await
        .assert_unauthorized();

    // Invalid token -> 401
    app.post("/api/v1/captures")
        .header("Authorization", "Bearer invalid-token-value")
        .json(json!({ "title": "Hello", "text": "Body" }))
        .await
        .assert_unauthorized();

    // Expired token -> 401
    app.post("/api/v1/captures")
        .header("Authorization", format!("Bearer {expired_plain}"))
        .json(json!({ "title": "Hello", "text": "Body" }))
        .await
        .assert_unauthorized();

    // Token lacking "capture" ability -> 403
    app.post("/api/v1/captures")
        .header("Authorization", format!("Bearer {mcp_plain}"))
        .json(json!({ "title": "Hello", "text": "Body" }))
        .await
        .assert_forbidden();

    // Valid capture token -> 201 + file created + IndexNote queued + last_used_at updated
    let queue = queue::fake();
    let res = app
        .post("/api/v1/captures")
        .header("Authorization", format!("Bearer {capture_plain}"))
        .json(json!({
            "title": "First Capture!",
            "text": "Quick thought about Rust.",
            "tags": ["rust", "#inbox"]
        }))
        .await;

    res.assert_created();
    let body = res.json();
    let path = body["data"]["path"].as_str().expect("path string");
    assert!(path.starts_with("00_raw/inbox/"));
    assert!(path.ends_with("-first-capture.md"));
    assert_eq!(body["data"]["title"], "First Capture!");
    assert_eq!(body["data"]["tags"], json!(["rust", "inbox"]));

    let raw = vault.read_file(path)?;
    let parsed = parse_frontmatter(&raw)?;
    assert_eq!(parsed.frontmatter["source"], "api");
    assert!(parsed.body.contains("Quick thought about Rust."));

    queue.assert_pushed_where::<IndexNote>(|job| job.path == path);

    let refreshed = ApiToken::find_or_fail(capture_token.id).await?;
    assert!(refreshed.last_used_at.is_some());

    // Duplicate capture title gets unique suffix instead of overwriting
    let dup_res = app
        .post("/api/v1/captures")
        .header("Authorization", format!("Bearer {capture_plain}"))
        .json(json!({ "title": "First Capture!", "text": "Second body" }))
        .await;
    dup_res.assert_created();
    let dup_path = dup_res.json()["data"]["path"].as_str().expect("dup path").to_string();
    assert_ne!(dup_path, path);
    assert!(dup_path.ends_with("-first-capture-2.md"));

    // Web clip endpoint -> 201 in 00_raw/web/
    let clip_res = app
        .post("/api/v1/web-clips")
        .header("Authorization", format!("Bearer {capture_plain}"))
        .json(json!({
            "url": "https://example.com/articles/rust-tips",
            "title": "Rust Tips",
            "content": "Useful ownership patterns.",
            "tags": ["web"]
        }))
        .await;
    clip_res.assert_created();
    let clip_path = clip_res.json()["data"]["path"].as_str().expect("clip path").to_string();
    assert!(clip_path.starts_with("00_raw/web/"));
    let clip_raw = vault.read_file(&clip_path)?;
    let clip_parsed = parse_frontmatter(&clip_raw)?;
    assert_eq!(clip_parsed.frontmatter["url"], "https://example.com/articles/rust-tips");
    assert_eq!(clip_parsed.frontmatter["source"], "web-clip");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn telegram_webhook_rejects_when_secret_unconfigured(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();

    app.post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "")
        .json(json!({ "message": { "message_id": 1, "chat": { "id": 123456789 }, "text": "hi" } }))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test(app = telegram_configured_app)]
async fn telegram_webhook_verifies_secret_allowed_chat_and_captures(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let _ctx = app::testing::vault_context().await?;

    // Missing or wrong secret -> 403
    app.post("/api/v1/webhooks/telegram")
        .json(json!({ "message": { "message_id": 10, "chat": { "id": 123456789 }, "text": "hi" } }))
        .await
        .assert_forbidden();

    app.post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "wrong-secret")
        .json(json!({ "message": { "message_id": 10, "chat": { "id": 123456789 }, "text": "hi" } }))
        .await
        .assert_forbidden();

    // Disallowed chat_id -> 403
    app.post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "super-secret-telegram-hook")
        .json(json!({ "message": { "message_id": 11, "chat": { "id": 999999 }, "text": "intruder" } }))
        .await
        .assert_forbidden();

    // Valid text message -> 201
    let queue = queue::fake();
    let created = app
        .post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "super-secret-telegram-hook")
        .json(json!({
            "message": {
                "message_id": 42,
                "chat": { "id": 123456789 },
                "from": { "username": "marcell" },
                "text": "Buy coffee beans\nAnd filter papers"
            }
        }))
        .await;
    created.assert_created();
    let path = created.json()["path"].as_str().expect("telegram path").to_string();
    assert!(path.starts_with("00_raw/inbox/"));
    assert!(path.ends_with("-telegram-42.md"));

    let raw = vault.read_file(&path)?;
    let parsed = parse_frontmatter(&raw)?;
    assert_eq!(parsed.frontmatter["source"], "telegram");
    assert_eq!(parsed.frontmatter["sender"], "marcell");
    assert_eq!(
        frontmatter_to_json(&parsed.frontmatter)["tags"],
        json!(["telegram", "inbox"])
    );
    queue.assert_pushed_where::<IndexNote>(|job| job.path == path);

    // Valid caption message -> 201
    let caption_res = app
        .post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "super-secret-telegram-hook")
        .json(json!({
            "message": {
                "message_id": 43,
                "chat": { "id": 123456789 },
                "caption": "Photo receipt note"
            }
        }))
        .await;
    caption_res.assert_created();

    // Update without text or caption -> 200 ok with path: null
    let ignored = app
        .post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "super-secret-telegram-hook")
        .json(json!({ "update_id": 99 }))
        .await;
    ignored.assert_ok();
    assert_eq!(ignored.json(), json!({ "ok": true, "path": null }));

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn capture_actions_write_atomic_notes_directly(_app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let ctx = app::testing::vault_context().await?;
    let _queue = queue::fake();

    let text_res = capture_text(&ctx, "Direct Note", "Body text", &["alpha".into()]).await?;
    assert!(vault.read_file(&text_res.path)?.contains("Body text"));

    let clip_res = capture_web_clip(&ctx, "https://rust-lang.org", None, "Clipped content", &[]).await?;
    assert!(clip_res.path.starts_with("00_raw/web/"));
    assert_eq!(clip_res.title, "rust-lang.org");

    let tg_res = capture_telegram(&ctx, "Voice memo transcript", Some("botuser"), Some(77)).await?;
    assert!(tg_res.path.ends_with("-telegram-77.md"));
    assert_eq!(tg_res.tags, vec!["telegram", "inbox"]);

    Ok(())
}

#[laravel::test]
async fn session_login_and_logout_work(app: Application) -> laravel::Result<()> {
    let user = create!(User::factory() {
        email: "session@example.com",
        password: "secret-password",
    })
    .await?;

    app.get("/login").await.assert_ok();

    let bad = app
        .post("/login")
        .form([("email", "session@example.com"), ("password", "wrong")])
        .await;
    bad.assert_guest();

    let good = app
        .post("/login")
        .form([("email", "session@example.com"), ("password", "secret-password")])
        .await;
    good.assert_redirect_to("/");
    good.assert_authenticated_as(&user);

    let logged_out = app.delete("/logout").with_cookies_from(&good).await;
    logged_out.assert_redirect_to("/login");
    logged_out.assert_guest();

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn console_user_and_token_create_commands_work(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();

    app.command("user:create --email=Alice@Example.com --name=Alice --password=password123")
        .await
        .assert_successful();

    let user = User::first_where(User::email.eq("alice@example.com"))
        .await?
        .expect("alice created");
    assert_eq!(user.name, "Alice");
    assert!(hash::check("password123", &user.password).await);

    let cmd = app
        .command("token:create --email=alice@example.com --name=cli --abilities=mcp,capture")
        .await;
    cmd.assert_successful();

    let plain_token = cmd.output().trim().to_string();
    assert_eq!(plain_token.len(), 40);

    let stored = ApiToken::first_where(ApiToken::token_hash.eq(ApiToken::hash_token(&plain_token)))
        .await?
        .expect("token stored");
    assert_eq!(stored.user_id, user.id);
    assert!(stored.has_ability("mcp"));
    assert!(stored.has_ability("capture"));

    // Grant default vault until `token:create --vault` lands in Wave 2 Stream B.
    let ctx = app::testing::vault_context().await?;
    ApiTokenVault::grant(stored.id, ctx.id(), None).await?;

    // Verify generated token actually authenticates HTTP capture route
    app.post("/api/v1/captures")
        .header("Authorization", format!("Bearer {plain_token}"))
        .json(json!({ "title": "From CLI token", "text": "Works!" }))
        .await
        .assert_created();

    Ok(())
}
