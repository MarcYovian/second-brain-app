use std::fs;
use std::path::PathBuf;

use app::config::VaultConfig;
use app::models::{ApiToken, ApiTokenVault, AutomationRun, Note, NoteChunk, NoteLink, NoteTask, TaskStatus, User};
use app::vault::{DEFAULT_MAX_CHUNK_CHARS, Vault, index_full_vault};
use laravel::http::StatusCode;
use laravel::model::create;
use laravel::rate_limit::TooManyAttempts;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tempfile::TempDir;

struct VaultGuard(PathBuf);

impl Drop for VaultGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn isolated_vault_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let personal = root.join("personal");
    fs::create_dir_all(&personal).expect("create personal vault dir");
    app::testing::configure()
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("VAULT_PATH", personal.to_string_lossy().as_ref())
        .create()
}

fn telegram_configured_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let personal = root.join("personal");
    fs::create_dir_all(&personal).expect("create personal vault dir");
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

async fn create_token_with_expiry(
    user: &User,
    name: &str,
    abilities: Value,
    expires_at: Option<laravel::time::Timestamp>,
) -> laravel::Result<(String, ApiToken)> {
    let ctx = app::testing::vault_context().await?;
    let (plain, hash) = ApiToken::generate_token();
    let model = match expires_at {
        Some(exp) => {
            create!(ApiToken {
                user_id: user.id,
                name,
                token_hash: &hash,
                abilities,
                expires_at: exp,
            })
            .await?
        }
        None => {
            create!(ApiToken {
                user_id: user.id,
                name,
                token_hash: &hash,
                abilities,
            })
            .await?
        }
    };
    ApiTokenVault::grant(model.id, ctx.id(), None).await?;
    Ok((plain, model))
}

async fn mcp_call_raw(app: &Application, token: &str, id: i64, method: &str, params: Value) -> Value {
    let res = app
        .post("/api/mcp")
        .token(token)
        .json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        }))
        .await;
    res.assert_ok();
    res.json()
}

async fn mcp_tool_call(app: &Application, token: &str, id: i64, name: &str, arguments: Value) -> Value {
    mcp_call_raw(
        app,
        token,
        id,
        "tools/call",
        json!({
            "name": name,
            "arguments": arguments,
        }),
    )
    .await
}

#[laravel::test(app = isolated_vault_app)]
async fn login_rate_limiting_throttles_per_ip_and_never_flashes_password(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    create!(User::factory() {
        email: "throttle@example.com",
        password: "correct-horse-battery",
    })
    .await?;

    let ip_a = [203, 0, 113, 10];
    let ip_b = [203, 0, 113, 11];

    for attempt in 0..10 {
        let res = app
            .post("/login")
            .with_ip(ip_a)
            .from("/login")
            .form([("email", "throttle@example.com"), ("password", "wrong-secret")])
            .await;

        res.assert_redirect();
        res.assert_guest();
        res.assert_session_missing_input("password");
        res.assert_header("x-ratelimit-limit", "10");
        res.assert_header("x-ratelimit-remaining", &(9 - attempt).to_string());
    }

    // 11th request from IP A is throttled with 429 Too Many Requests.
    app.post("/login")
        .with_ip(ip_a)
        .from("/login")
        .form([("email", "throttle@example.com"), ("password", "wrong-secret")])
        .await
        .assert_too_many_requests()
        .assert_header("x-ratelimit-limit", "10")
        .assert_header("x-ratelimit-remaining", "0")
        .assert_header_present("retry-after")
        .assert_error::<TooManyAttempts>();

    // Separate IP B is NOT throttled.
    app.post("/login")
        .with_ip(ip_b)
        .from("/login")
        .form([("email", "throttle@example.com"), ("password", "wrong-secret")])
        .await
        .assert_redirect()
        .assert_guest()
        .assert_session_missing_input("password")
        .assert_header("x-ratelimit-remaining", "9");

    // Validation failure on POST /login also never flashes password.
    app.post("/login")
        .with_ip([203, 0, 113, 12])
        .from("/login")
        .form([("email", "not-an-email"), ("password", "super-secret-input")])
        .await
        .assert_redirect_back_with_errors(&["email"])
        .assert_guest()
        .assert_session_missing_input("password");

    // Time travel restores IP A capacity.
    app.travel(2.minutes());
    app.post("/login")
        .with_ip(ip_a)
        .from("/login")
        .form([("email", "throttle@example.com"), ("password", "correct-horse-battery")])
        .await
        .assert_redirect_to("/");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn api_rate_limiting_enforces_harvest_and_mcp_buckets_per_user(app: Application) -> laravel::Result<()> {
    app.freeze_time();
    let (vault, _guard) = test_vault();
    let user_a = User::factory().create().await?;
    let user_b = User::factory().create().await?;

    let (a_harvest, _) = create_token_with_expiry(&user_a, "a-harvest", json!(["harvest"]), None).await?;
    let (b_harvest, _) = create_token_with_expiry(&user_b, "b-harvest", json!(["harvest"]), None).await?;
    let (a_mcp, _) = create_token_with_expiry(&user_a, "a-mcp", json!(["mcp"]), None).await?;
    let (b_mcp, _) = create_token_with_expiry(&user_b, "b-mcp", json!(["mcp"]), None).await?;

    // 1. Harvest bucket: 60/min per authenticated user.
    for i in 0..60 {
        let res = app
            .post("/api/v1/daily-harvests")
            .token(&a_harvest)
            .json(json!({ "date": "2026-12-13", "items": [] }))
            .await;
        res.assert_unprocessable();
        res.assert_header("x-ratelimit-limit", "60");
        res.assert_header("x-ratelimit-remaining", &(59 - i).to_string());
    }

    app.post("/api/v1/daily-harvests")
        .token(&a_harvest)
        .json(json!({ "date": "2026-12-13", "items": [] }))
        .await
        .assert_too_many_requests()
        .assert_header("x-ratelimit-limit", "60")
        .assert_header("x-ratelimit-remaining", "0")
        .assert_header_present("retry-after")
        .assert_error::<TooManyAttempts>();

    // User B is NOT throttled by User A's harvest usage.
    app.post("/api/v1/daily-harvests")
        .token(&b_harvest)
        .json(json!({ "date": "2026-12-13", "items": [] }))
        .await
        .assert_unprocessable()
        .assert_header("x-ratelimit-remaining", "59");

    // 2. MCP bucket: 120/min isolated from harvest bucket.
    for i in 0..120 {
        let res = app
            .post("/api/mcp")
            .token(&a_mcp)
            .json(json!({ "jsonrpc": "2.0", "id": i + 1, "method": "ping", "params": {} }))
            .await;
        res.assert_ok();
        res.assert_header("x-ratelimit-limit", "120");
        res.assert_header("x-ratelimit-remaining", &(119 - i).to_string());
    }

    app.post("/api/mcp")
        .token(&a_mcp)
        .json(json!({ "jsonrpc": "2.0", "id": 999, "method": "ping", "params": {} }))
        .await
        .assert_too_many_requests()
        .assert_header("x-ratelimit-limit", "120")
        .assert_header("x-ratelimit-remaining", "0")
        .assert_header_present("retry-after")
        .assert_error::<TooManyAttempts>();

    // User B's MCP bucket is unaffected.
    app.post("/api/mcp")
        .token(&b_mcp)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": {} }))
        .await
        .assert_ok()
        .assert_header("x-ratelimit-remaining", "119");

    // Travel forward 2 minutes and verify User A's capacity recovers.
    app.travel(2.minutes());
    app.post("/api/mcp")
        .token(&a_mcp)
        .json(json!({ "jsonrpc": "2.0", "id": 1000, "method": "ping", "params": {} }))
        .await
        .assert_ok();

    assert!(vault.list_files(true, None)?.is_empty());
    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn csrf_rejects_cross_site_web_mutations_but_allows_stateless_api_routes(
    app: Application,
) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = create!(User::factory() {
        email: "csrf-session@example.com",
        password: "csrf-password-123",
    })
    .await?;
    let _ctx = app::testing::vault_context().await?;
    let (_, token_row) = create_token_with_expiry(&user, "user-tok", json!(["mcp"]), None).await?;
    let (mcp_token, _) = create_token_with_expiry(&user, "mcp", json!(["mcp"]), None).await?;
    let (capture_token, _) = create_token_with_expiry(&user, "cap", json!(["capture"]), None).await?;

    // Cross-site POST /v/personal/notes without CSRF token -> 403 with X-CSRF-Error: token-mismatch
    app.post("/v/personal/notes")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .form([("path", "02_wiki/csrf-test.md"), ("content", "should fail")])
        .await
        .assert_forbidden()
        .assert_header("x-csrf-error", "token-mismatch");
    assert!(Note::query().count().await? == 0);
    assert!(vault.list_files(true, None)?.is_empty());

    // Cross-site DELETE /api-tokens/{id} without CSRF token -> 403
    app.delete(format!("/api-tokens/{}", token_row.id))
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_forbidden()
        .assert_header("x-csrf-error", "token-mismatch");
    assert!(ApiToken::find(token_row.id).await?.is_some());

    // Cross-site POST /v/personal/automations without CSRF token -> 403
    app.post("/v/personal/automations")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .form([("name", "vault:lint")])
        .await
        .assert_forbidden()
        .assert_header("x-csrf-error", "token-mismatch");
    assert!(AutomationRun::query().count().await? == 0);

    // Cross-site DELETE /logout without CSRF token -> 403
    app.delete("/logout")
        .acting_as(&user)
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_forbidden()
        .assert_header("x-csrf-error", "token-mismatch");

    // Cross-site POST /v/personal/notes WITH valid session cookie + X-CSRF-TOKEN header succeeds
    let logged_in = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "csrf-password-123")])
        .await;
    logged_in.assert_redirect_to("/");

    let page = app.get("/v/personal/notes/create").with_cookies_from(&logged_in).await;
    page.assert_ok();
    let csrf_token = page.cookie("XSRF-TOKEN").expect("XSRF-TOKEN cookie present");
    app.post("/v/personal/notes")
        .with_cookies_from(&page)
        .header("sec-fetch-site", "cross-site")
        .header("x-csrf-token", &csrf_token)
        .form([
            ("path", "02_wiki/csrf-allowed.md"),
            ("content", "# Allowed\nValid CSRF."),
        ])
        .await
        .assert_redirect();
    assert!(vault.read_file("02_wiki/csrf-allowed.md").is_ok());

    // Stateless API routes remain unaffected by Sec-Fetch-Site: cross-site
    app.post("/api/mcp")
        .token(&mcp_token)
        .header("sec-fetch-site", "cross-site")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": {} }))
        .await
        .assert_ok()
        .assert_header_missing("x-csrf-error");

    app.post("/api/v1/captures")
        .token(&capture_token)
        .header("sec-fetch-site", "cross-site")
        .json(json!({ "title": "Cross Site API", "text": "Allowed stateless API capture." }))
        .await
        .assert_created()
        .assert_header_missing("x-csrf-error");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn auth_idor_malformed_headers_abilities_and_expiry_matrix(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let user_a = User::factory().create().await?;
    let user_b = User::factory().create().await?;

    let (mcp_only, _) = create_token_with_expiry(&user_a, "mcp", json!(["mcp"]), None).await?;
    let (capture_only, _) = create_token_with_expiry(&user_a, "capture", json!(["capture"]), None).await?;
    let (harvest_only, _) = create_token_with_expiry(&user_a, "harvest", json!(["harvest"]), None).await?;
    let (empty_abilities, _) = create_token_with_expiry(&user_a, "empty", json!([]), None).await?;
    let (wildcard, user_a_token) = create_token_with_expiry(&user_a, "wildcard", json!(["*"]), None).await?;
    let (expired, _) = create_token_with_expiry(
        &user_a,
        "expired",
        json!(["*"]),
        Some(laravel::now().minus(10.minutes()).timestamp()),
    )
    .await?;

    // Cross-user IDOR: User B cannot revoke User A's token.
    app.delete(format!("/api-tokens/{}", user_a_token.id))
        .acting_as(&user_b)
        .await
        .assert_forbidden();
    assert!(ApiToken::find(user_a_token.id).await?.is_some());

    let endpoints = [
        (
            "/api/mcp",
            json!({ "jsonrpc": "2.0", "id": 1, "method": "ping", "params": {} }),
        ),
        ("/api/v1/captures", json!({ "title": "Auth Check", "text": "Body" })),
        (
            "/api/v1/web-clips",
            json!({ "url": "https://example.com/a", "content": "Body" }),
        ),
        (
            "/api/v1/daily-harvests",
            json!({ "date": "2026-12-13", "items": [{ "source": "git", "text": "Commit 1" }] }),
        ),
    ];

    // Malformed / non-bearer Authorization headers & expired token -> 401 across all bearer endpoints.
    for (path, payload) in &endpoints {
        app.post(*path).json(payload.clone()).await.assert_unauthorized();

        app.post(*path)
            .header("Authorization", "Basic dXNlcjpwYXNz")
            .json(payload.clone())
            .await
            .assert_unauthorized();

        app.post(*path)
            .header("Authorization", "Bearer ")
            .json(payload.clone())
            .await
            .assert_unauthorized();

        app.post(*path)
            .header("Authorization", "Bearer invalid-token-value")
            .json(payload.clone())
            .await
            .assert_unauthorized();

        app.post(format!("{path}?token={wildcard}"))
            .json(payload.clone())
            .await
            .assert_unauthorized();

        app.post(*path)
            .header("X-API-Key", &wildcard)
            .json(payload.clone())
            .await
            .assert_unauthorized();

        app.post(*path)
            .token(&expired)
            .json(payload.clone())
            .await
            .assert_unauthorized();
    }

    // Cross-ability matrix:
    // mcp-only -> 200 on /api/mcp, 403 on capture/web-clips/daily-harvests
    app.post("/api/mcp")
        .token(&mcp_only)
        .json(endpoints[0].1.clone())
        .await
        .assert_ok();
    for (path, payload) in &endpoints[1..] {
        app.post(*path)
            .token(&mcp_only)
            .json(payload.clone())
            .await
            .assert_forbidden();
    }

    // capture-only -> 403 on /api/mcp and /api/v1/daily-harvests; 201 on captures and web-clips
    app.post("/api/mcp")
        .token(&capture_only)
        .json(endpoints[0].1.clone())
        .await
        .assert_forbidden();
    app.post("/api/v1/captures")
        .token(&capture_only)
        .json(endpoints[1].1.clone())
        .await
        .assert_created();
    app.post("/api/v1/web-clips")
        .token(&capture_only)
        .json(endpoints[2].1.clone())
        .await
        .assert_created();
    app.post("/api/v1/daily-harvests")
        .token(&capture_only)
        .json(endpoints[3].1.clone())
        .await
        .assert_forbidden();

    // harvest-only -> 403 on /api/mcp, captures, web-clips; 201 on daily-harvests
    for (path, payload) in &endpoints[..3] {
        app.post(*path)
            .token(&harvest_only)
            .json(payload.clone())
            .await
            .assert_forbidden();
    }
    app.post("/api/v1/daily-harvests")
        .token(&harvest_only)
        .json(endpoints[3].1.clone())
        .await
        .assert_created();

    // Empty abilities [] -> 403 on all 4 endpoints
    for (path, payload) in &endpoints {
        app.post(*path)
            .token(&empty_abilities)
            .json(payload.clone())
            .await
            .assert_forbidden();
    }

    // Wildcard ["*"] -> allowed on all 4 endpoints
    app.post("/api/mcp")
        .token(&wildcard)
        .json(endpoints[0].1.clone())
        .await
        .assert_ok();
    app.post("/api/v1/captures")
        .token(&wildcard)
        .json(endpoints[1].1.clone())
        .await
        .assert_created();
    app.post("/api/v1/web-clips")
        .token(&wildcard)
        .json(endpoints[2].1.clone())
        .await
        .assert_created();
    app.post("/api/v1/daily-harvests")
        .token(&wildcard)
        .json(endpoints[3].1.clone())
        .await
        .assert_created();

    Ok(())
}

#[laravel::test(app = telegram_configured_app)]
async fn telegram_webhook_rejects_missing_wrong_prefix_secrets_and_disallowed_chats(
    app: Application,
) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let valid_payload = json!({
        "message": {
            "message_id": 500,
            "chat": { "id": 123456789 },
            "text": "Should not be captured"
        }
    });

    // Missing header -> 403
    app.post("/api/v1/webhooks/telegram")
        .json(valid_payload.clone())
        .await
        .assert_forbidden();

    // Wrong secret -> 403
    app.post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "completely-wrong")
        .json(valid_payload.clone())
        .await
        .assert_forbidden();

    // Prefix match (shorter) -> 403
    app.post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "super-secret")
        .json(valid_payload.clone())
        .await
        .assert_forbidden();

    // Prefix match (longer with extra suffix) -> 403
    app.post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "super-secret-telegram-hook-extra")
        .json(valid_payload)
        .await
        .assert_forbidden();

    // Disallowed chat.id with valid secret -> 403 and zero files written
    app.post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "super-secret-telegram-hook")
        .json(json!({
            "message": {
                "message_id": 501,
                "chat": { "id": 987654321 },
                "text": "Intruder message"
            }
        }))
        .await
        .assert_forbidden();

    // Malformed JSON body with valid secret -> rejected cleanly without 500 and zero files written
    let bad_json_res = app
        .post("/api/v1/webhooks/telegram")
        .header("X-Telegram-Bot-Api-Secret-Token", "super-secret-telegram-hook")
        .header("content-type", "application/json")
        .body("{not-json")
        .await;
    assert!(
        !bad_json_res.status().is_server_error(),
        "malformed telegram JSON triggered 500: {} {}",
        bad_json_res.status(),
        bad_json_res.text()
    );

    assert!(vault.list_files(true, None)?.is_empty());
    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn web_notes_rejects_traversal_hidden_git_empty_and_duplicate_paths(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    vault.write_atomic("02_wiki/existing.md", "# Existing\nSafe note.\n", true)?;
    let ctx = app::testing::vault_context().await?;
    index_full_vault(&ctx, true).await?;

    let invalid_paths = [
        "../escape.md",
        "../../escape.md",
        r"..\escape.md",
        "/etc/passwd",
        ".git/config",
        "sub/.git/hooks/pre-commit",
        "",
        "   ",
        ".md",
        "04_archive/trash/sneaky.md",
        "02_wiki/existing",
        "02_wiki/existing.md",
    ];

    for bad_path in invalid_paths {
        // JSON submission -> 422 validation error on "path"
        app.post("/v/personal/notes")
            .acting_as(&user)
            .from("/v/personal/notes/create")
            .json(json!({
                "path": bad_path,
                "title": "Bad Note",
                "content": "Should never be written."
            }))
            .await
            .assert_unprocessable()
            .assert_invalid(&["path"]);

        // Form submission -> redirect back with validation error on "path"
        app.post("/v/personal/notes")
            .acting_as(&user)
            .from("/v/personal/notes/create")
            .form([
                ("path", bad_path),
                ("title", "Bad Note"),
                ("content", "Should never be written."),
            ])
            .await
            .assert_redirect_back_with_errors(&["path"]);
    }

    // Verify no escaped files exist in parent temp dir or inside vault
    if let Some(parent) = vault.root().parent() {
        assert!(!parent.join("escape.md").exists());
    }
    let files: Vec<String> = vault
        .list_files(true, None)?
        .into_iter()
        .map(|p| p.to_string())
        .collect();
    assert_eq!(files, vec!["02_wiki/existing.md"]);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn mcp_rejects_protocol_errors_and_path_traversal_across_all_file_tools(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    vault.write_atomic("02_wiki/target.md", "# Target\nOriginal body.\n", true)?;

    let user = User::factory().create().await?;
    let (token, _) = create_token_with_expiry(&user, "mcp", json!(["mcp"]), None).await?;

    // JSON-RPC protocol errors
    let parse_err = app
        .post("/api/mcp")
        .token(&token)
        .header("content-type", "application/json")
        .body("{broken-json")
        .await;
    parse_err.assert_ok();
    assert_eq!(parse_err.json()["error"]["code"], -32700);

    let non_obj = app
        .post("/api/mcp")
        .token(&token)
        .header("content-type", "application/json")
        .body("[1, 2, 3]")
        .await;
    non_obj.assert_ok();
    assert_eq!(non_obj.json()["error"]["code"], -32600);

    let bad_ver = app
        .post("/api/mcp")
        .token(&token)
        .json(json!({ "jsonrpc": "1.0", "id": 1, "method": "ping" }))
        .await;
    bad_ver.assert_ok();
    assert_eq!(bad_ver.json()["error"]["code"], -32600);

    let unknown_method = mcp_call_raw(&app, &token, 2, "resources/read", json!({})).await;
    assert_eq!(unknown_method["error"]["code"], -32601);

    let unknown_tool = mcp_tool_call(&app, &token, 3, "nonexistent_tool", json!({})).await;
    assert_eq!(unknown_tool["error"]["code"], -32602);

    // Missing required params across file tools -> -32602
    for (tool, args) in [
        ("get_file_contents", json!({})),
        ("put_content", json!({ "file_path": "02_wiki/x.md" })),
        ("append_content", json!({ "file_path": "02_wiki/x.md" })),
        ("patch_content", json!({ "file_path": "02_wiki/x.md", "target": "# H" })),
        ("delete_file", json!({})),
        ("move_file", json!({ "source_path": "02_wiki/target.md" })),
        ("create_dir", json!({})),
    ] {
        let res = mcp_tool_call(&app, &token, 10, tool, args).await;
        assert_eq!(
            res["error"]["code"], -32602,
            "expected -32602 for missing params on {tool}, got {res}"
        );
    }

    // Path traversal payloads across all 8 file tools
    let bad_paths = ["../secret.md", ".git/HEAD", "/etc/passwd", "sub/../../escape.md"];
    let mut rpc_id = 100i64;

    for bad_path in bad_paths {
        let cases = [
            ("get_file_contents", json!({ "file_path": bad_path })),
            (
                "put_content",
                json!({ "file_path": bad_path, "content": "pwned", "overwrite": true }),
            ),
            ("append_content", json!({ "file_path": bad_path, "content": "pwned" })),
            (
                "patch_content",
                json!({ "file_path": bad_path, "target": "# Target", "content": "pwned" }),
            ),
            ("delete_file", json!({ "file_path": bad_path, "permanent": true })),
            (
                "move_file",
                json!({ "source_path": bad_path, "target_path": "02_wiki/moved.md" }),
            ),
            (
                "move_file",
                json!({ "source_path": "02_wiki/target.md", "target_path": bad_path }),
            ),
            ("create_dir", json!({ "dir_path": bad_path })),
            ("list_files_in_dir", json!({ "dir_path": bad_path })),
        ];

        for (tool, args) in cases {
            rpc_id += 1;
            let res = mcp_tool_call(&app, &token, rpc_id, tool, args).await;
            assert!(
                res.get("error").is_none(),
                "expected tool-level error, not rpc error for {tool} ({bad_path}): {res}"
            );
            assert_eq!(
                res["result"]["isError"], true,
                "expected isError=true for {tool} with path {bad_path}, got {res}"
            );
        }
    }

    // Symlink escape inside vault must also fail with isError: true
    let outside_dir = TempDir::new().expect("create outside temp dir");
    let outside_file = outside_dir.path().join("outside-secret.md");
    fs::write(&outside_file, "TOP SECRET").expect("write outside file");

    #[cfg(unix)]
    {
        let symlink_path = vault.root().join("02_wiki/link-escape.md");
        std::os::unix::fs::symlink(&outside_file, &symlink_path).expect("create symlink");

        let read_sym = mcp_tool_call(
            &app,
            &token,
            901,
            "get_file_contents",
            json!({ "file_path": "02_wiki/link-escape.md" }),
        )
        .await;
        assert_eq!(read_sym["result"]["isError"], true);

        let write_sym = mcp_tool_call(
            &app,
            &token,
            902,
            "put_content",
            json!({ "file_path": "02_wiki/link-escape.md", "content": "overwritten", "overwrite": true }),
        )
        .await;
        assert_eq!(write_sym["result"]["isError"], true);
        assert_eq!(fs::read_to_string(&outside_file).expect("read outside"), "TOP SECRET");
        let _ = fs::remove_file(&symlink_path);
    }

    if let Some(parent) = vault.root().parent() {
        assert!(!parent.join("secret.md").exists());
        assert!(!parent.join("escape.md").exists());
    }
    let files: Vec<String> = vault
        .list_files(true, None)?
        .into_iter()
        .map(|p| p.to_string())
        .collect();
    assert_eq!(files, vec!["02_wiki/target.md"]);

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn content_boundary_unicode_large_note_404_and_search_edge_cases(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let (capture_token, _) = create_token_with_expiry(&user, "cap", json!(["capture"]), None).await?;
    let (harvest_token, _) = create_token_with_expiry(&user, "harv", json!(["harvest"]), None).await?;

    // 1. Unicode / emoji / Indonesian note title, tags, and content via web & API capture
    let unicode_content = "---\ntitle: Catatan Arsitektur Otak Kedua 🚀\ntags:\n  - catatan-harian\n  - ide/sistem\n  - 🧠\n---\n\n# Ringkasan Sistem\nPemikiran terdistribusi dengan Rust & PostgreSQL 💡.\n- [ ] Uji ketahanan indeksasi [high]\n";
    app.post("/v/personal/notes")
        .acting_as(&user)
        .form([("path", "02_wiki/catatan-otak-kedua"), ("content", unicode_content)])
        .await
        .assert_redirect();

    let unicode_note = Note::query()
        .filter(Note::path.eq("02_wiki/catatan-otak-kedua.md"))
        .first()
        .await?
        .expect("unicode note indexed");
    assert_eq!(unicode_note.title, "Catatan Arsitektur Otak Kedua 🚀");

    app.post("/api/v1/captures")
        .token(&capture_token)
        .json(json!({
            "title": "Ide Kilat Pagi Hari ☀️",
            "text": "Sinkronisasi catatan harian berjalan otomatis.",
            "tags": ["catatan-harian", "🧠"]
        }))
        .await
        .assert_created();

    // 2. Empty markdown file indexed and viewed without 500
    app.post("/v/personal/notes")
        .acting_as(&user)
        .form([("path", "02_wiki/empty-note"), ("content", "")])
        .await
        .assert_redirect();

    let empty_note = Note::query()
        .filter(Note::path.eq("02_wiki/empty-note.md"))
        .first()
        .await?
        .expect("empty note indexed");
    let empty_chunks = NoteChunk::query()
        .filter(NoteChunk::note_id.eq(empty_note.id))
        .count()
        .await?;
    assert_eq!(empty_chunks, 0);

    app.get(format!("/v/personal/notes/{}", empty_note.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Notes/Show")
        .equals("content", "")
        .equals("missing_on_disk", false);

    // 3. Large (> 10 KB) multi-section note chunking and indexing
    let mut large_body = String::from("---\ntitle: Large Architecture Spec\n---\n\n");
    for section_idx in 1..=12 {
        large_body.push_str(&format!("## Section {section_idx}\n\n"));
        for para_idx in 1..=5 {
            large_body.push_str(&format!(
                "Paragraph {para_idx} of section {section_idx}: resilient distributed knowledge pipelines keep indexing fast and deterministic across restarts and schema updates. "
            ));
            large_body.push_str("Additional padding words to guarantee chunk splitting across boundaries cleanly without cutting words in half.\n\n");
        }
    }
    large_body.push_str("## Final Marker\n\nNeedle token: QUANTUM_LEAP_TAIL_MARKER.\n");
    assert!(
        large_body.len() > 10_000,
        "large note should exceed 10 KB (was {})",
        large_body.len()
    );

    app.post("/v/personal/notes")
        .acting_as(&user)
        .form([("path", "02_wiki/large-spec"), ("content", large_body.as_str())])
        .await
        .assert_redirect();

    let large_note = Note::query()
        .filter(Note::path.eq("02_wiki/large-spec.md"))
        .first()
        .await?
        .expect("large note indexed");
    let chunks = NoteChunk::query()
        .filter(NoteChunk::note_id.eq(large_note.id))
        .order_by(NoteChunk::position.asc())
        .get()
        .await?;
    assert!(chunks.len() >= 9, "expected multi-section chunks, got {}", chunks.len());
    for chunk in &chunks {
        assert!(
            chunk.content.chars().count() <= DEFAULT_MAX_CHUNK_CHARS,
            "chunk exceeded max chars: {}",
            chunk.content.chars().count()
        );
    }

    // 4. 404 for nonexistent note & task IDs
    app.get("/v/personal/notes/999999")
        .acting_as(&user)
        .await
        .assert_not_found();
    app.put("/v/personal/tasks/999999")
        .acting_as(&user)
        .json(json!({ "status": "done" }))
        .await
        .assert_not_found();

    // 5. Invalid PUT /v/personal/tasks/{id} status rejected cleanly without corrupting markdown file
    let task = NoteTask::query()
        .filter(NoteTask::note_id.eq(unicode_note.id))
        .first()
        .await?
        .expect("task exists");
    let before_disk = vault.read_file("02_wiki/catatan-otak-kedua.md")?;

    app.put(format!("/v/personal/tasks/{}", task.id))
        .acting_as(&user)
        .from("/v/personal/tasks")
        .json(json!({ "status": "bogus" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["status"]);

    app.put(format!("/v/personal/tasks/{}", task.id))
        .acting_as(&user)
        .from("/v/personal/tasks")
        .form([("status", "bogus")])
        .await
        .assert_redirect_back_with_errors(&["status"]);

    assert_eq!(vault.read_file("02_wiki/catatan-otak-kedua.md")?, before_disk);
    let refreshed_task = NoteTask::find_or_fail(task.id).await?;
    assert_eq!(refreshed_task.status, TaskStatus::Todo);

    // 6. Daily harvest rejects empty items and invalid date "2026-99-99" with 422 and zero files
    app.post("/api/v1/daily-harvests")
        .token(&harvest_token)
        .json(json!({ "date": "2026-12-13", "items": [] }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["items"]);

    app.post("/api/v1/daily-harvests")
        .token(&harvest_token)
        .json(json!({
            "date": "2026-99-99",
            "items": [{ "source": "git", "text": "Bad date commit" }]
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["date"]);

    assert!(
        vault
            .list_files(true, None)?
            .into_iter()
            .all(|p| !p.as_str().starts_with("03_daily/"))
    );

    // 7. GET /v/personal/search edge cases: empty q, SQL/regex metacharacters, invalid mode -> zero 500s
    for empty_uri in [
        "/v/personal/search",
        "/v/personal/search?q=",
        "/v/personal/search?q=%20%20%20",
    ] {
        let res = app.get(empty_uri).acting_as(&user).await;
        res.assert_ok();
        assert_eq!(res.json()["results"], json!([]));
    }

    let tricky_queries = [
        "' OR 1=1 --",
        "%_\\",
        "[unclosed",
        "a & | ! () :* <>",
        "\"quoted\" \\ slash",
        "QUANTUM_LEAP_TAIL_MARKER",
        "terdistribusi",
        "🚀",
    ];
    for mode in ["text", "semantic", "hybrid", "bogus", ""] {
        for q in tricky_queries {
            let url = format!(
                "/v/personal/search?q={}&mode={}&limit=0",
                percent_encode(q),
                percent_encode(mode)
            );
            let res = app.get(url).acting_as(&user).await;
            let status = res.status();
            assert!(
                status == StatusCode::OK || status == StatusCode::UNPROCESSABLE_ENTITY,
                "unexpected status {status} for mode={mode} q={q}: {}",
                res.text()
            );
        }
    }

    // Confirm tail marker in large note and Indonesian query both hit in text mode
    let tail_hit = app
        .get("/v/personal/search?q=QUANTUM_LEAP_TAIL_MARKER&mode=text")
        .acting_as(&user)
        .await;
    tail_hit.assert_ok();
    assert!(!tail_hit.json()["results"].as_array().expect("results").is_empty());

    let id_hit = app
        .get("/v/personal/search?q=terdistribusi&mode=text")
        .acting_as(&user)
        .await;
    id_hit.assert_ok();
    assert!(!id_hit.json()["results"].as_array().expect("results").is_empty());

    // 8. Boundary/malformed edge probes (must NOT 500)
    // 8a. Non-numeric limit on GET /v/personal/search (must NOT 500)
    let bad_limit_res = app.get("/v/personal/search?q=rust&limit=abc").acting_as(&user).await;
    assert!(
        !bad_limit_res.status().is_server_error(),
        "invalid limit query triggered 500: {} {}",
        bad_limit_res.status(),
        bad_limit_res.text()
    );

    // 8b. Invalid / non-http URL on POST /api/v1/web-clips
    app.post("/api/v1/web-clips")
        .token(&capture_token)
        .json(json!({
            "url": "not-a-valid-url",
            "content": "Should be rejected"
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["url"]);

    app.post("/api/v1/web-clips")
        .token(&capture_token)
        .json(json!({
            "url": "javascript:alert(1)",
            "content": "Should be rejected"
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["url"]);

    // 8c. Malformed YAML frontmatter on POST /v/personal/notes and PUT /v/personal/notes/{id} -> 422, zero files written/corrupted
    app.post("/v/personal/notes")
        .acting_as(&user)
        .from("/v/personal/notes/create")
        .json(json!({
            "path": "02_wiki/bad-yaml",
            "title": "Valid Title",
            "content": "---\nbad: [unclosed\n---\n\nBody.\n"
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["content"]);

    app.post("/v/personal/notes")
        .acting_as(&user)
        .from("/v/personal/notes/create")
        .json(json!({
            "path": "02_wiki/bad-yaml",
            "content": "---\n- not-a-mapping\n---\n\nBody.\n"
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["content"]);
    assert!(vault.read_file("02_wiki/bad-yaml.md").is_err());

    let before_empty = vault.read_file("02_wiki/empty-note.md")?;
    app.put(format!("/v/personal/notes/{}", empty_note.id))
        .acting_as(&user)
        .from(&format!("/v/personal/notes/{}/edit", empty_note.id))
        .json(json!({ "content": "---\nbad: [unclosed\n---\n\nBody.\n" }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["content"]);
    assert_eq!(vault.read_file("02_wiki/empty-note.md")?, before_empty);

    // 8d. Oversized path (> 255 chars) rejected cleanly with 422
    let oversized_path = format!("02_wiki/{}", "p".repeat(250));
    app.post("/v/personal/notes")
        .acting_as(&user)
        .from("/v/personal/notes/create")
        .json(json!({
            "path": oversized_path,
            "content": "Should be rejected"
        }))
        .await
        .assert_unprocessable()
        .assert_invalid(&["path"]);

    // 8e. Very long title / heading / breadcrumb / wikilink (> 255 chars) indexes cleanly without 500
    let long_title = "T".repeat(300);
    let long_heading = "H".repeat(300);
    let long_link = "L".repeat(300);
    app.post("/v/personal/notes")
        .acting_as(&user)
        .from("/v/personal/notes/create")
        .form([
            ("path", "02_wiki/long-headers"),
            ("title", long_title.as_str()),
            (
                "content",
                &format!("# {long_heading}\n\n## {long_heading}\n\nSee [[{long_link}]].\n"),
            ),
        ])
        .await
        .assert_redirect();

    let indexed_long = Note::query()
        .filter(Note::path.eq("02_wiki/long-headers.md"))
        .first()
        .await?
        .expect("long-headers note indexed");
    assert_eq!(indexed_long.title.chars().count(), 255);

    let long_chunks = NoteChunk::query()
        .filter(NoteChunk::note_id.eq(indexed_long.id))
        .get()
        .await?;
    assert!(!long_chunks.is_empty());
    for chunk in long_chunks {
        assert!(chunk.heading.chars().count() <= 255);
        assert!(chunk.breadcrumb.chars().count() <= 255);
    }

    let long_links = NoteLink::query()
        .filter(NoteLink::source_note_id.eq(indexed_long.id))
        .get()
        .await?;
    assert_eq!(long_links.len(), 1);
    assert_eq!(long_links[0].target_path.chars().count(), 255);

    Ok(())
}

fn percent_encode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}
