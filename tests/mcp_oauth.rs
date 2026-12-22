use std::path::PathBuf;

use app::config::VaultConfig;
use app::models::{ApiToken, ApiTokenVault, OAuthClient, OAuthRefreshToken, User};
use app::vault::{Vault, index_full_vault};
use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use laravel::http::StatusCode;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;

const GEMINI_REDIRECT_URI: &str =
    "https://oauth-redirect.googleusercontent.com/r/user_bound_custom-mcp-7bdac6e4e5252eaab98017d5";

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
        .with_env("APP_URL", "https://brain.example.com")
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("VAULT_PATH", personal.to_string_lossy().as_ref())
        .with_env("OAUTH_ALLOW_DCR", "false")
        .create()
}

fn dcr_enabled_app() -> Application {
    let dir = TempDir::new().expect("create temp vault");
    let root = dir.keep();
    let personal = root.join("personal");
    std::fs::create_dir_all(&personal).expect("create personal vault dir");
    app::testing::configure()
        .with_env("APP_URL", "https://brain.example.com")
        .with_env("VAULTS_ROOT", root.to_string_lossy().as_ref())
        .with_env("VAULT_PATH", personal.to_string_lossy().as_ref())
        .with_env("OAUTH_ALLOW_DCR", "true")
        .create()
}

fn test_vault() -> (Vault, VaultGuard) {
    let cfg = laravel::config().section::<VaultConfig>().clone();
    let vault = Vault::new(&cfg.path).expect("open isolated vault");
    (vault, VaultGuard(cfg.vaults_root))
}

fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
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

async fn seed_note(vault: &Vault) -> laravel::Result<()> {
    vault.write_atomic(
        "02_wiki/mcp-oauth-note.md",
        "---\ntitle: MCP OAuth Verification\ntags:\n  - security\n---\n\nOAuth 2.1 works with Second Brain.\n",
        true,
    )?;
    let ctx = app::testing::vault_context().await?;
    index_full_vault(&ctx, true).await?;
    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn mcp_returns_rfc9728_www_authenticate_challenge_and_well_known_metadata(
    app: Application,
) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let ctx = app::testing::vault_context().await?;

    // Unauthenticated POST /api/mcp returns 401 with RFC 9728 WWW-Authenticate header.
    let res = app
        .post("/api/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .await;
    res.assert_unauthorized()
        .assert_header_contains(
            "www-authenticate",
            "Bearer resource_metadata=\"https://brain.example.com/.well-known/oauth-protected-resource/api/mcp\"",
        )
        .assert_header_contains("www-authenticate", "scope=\"mcp\"");

    // Token lacking `mcp` ability returns 403 with insufficient_scope WWW-Authenticate header.
    let (capture_only, capture_hash) = ApiToken::generate_token();
    let capture_token = create!(ApiToken {
        user_id: user.id,
        name: "capture-only",
        token_hash: &capture_hash,
        abilities: json!(["capture"]),
    })
    .await?;
    ApiTokenVault::grant(capture_token.id, ctx.id(), None).await?;

    let forbidden = app
        .post("/api/mcp")
        .token(&capture_only)
        .json(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
        .await;
    forbidden
        .assert_forbidden()
        .assert_header_contains("www-authenticate", "error=\"insufficient_scope\"")
        .assert_header_contains("www-authenticate", "scope=\"mcp\"");

    // Root protected resource metadata returns 404 so multi-vault clients follow WWW-Authenticate path-specific URLs.
    app.get("/.well-known/oauth-protected-resource")
        .await
        .assert_not_found();

    // Path-specific protected resource metadata for /api/mcp.
    let meta = app.get("/.well-known/oauth-protected-resource/api/mcp").await;
    meta.assert_ok();
    let body: Value = meta.json();
    assert_eq!(body["resource"], "https://brain.example.com/api/mcp");
    assert_eq!(body["authorization_servers"], json!(["https://brain.example.com"]));
    assert_eq!(body["bearer_methods_supported"], json!(["header"]));
    assert_eq!(body["scopes_supported"], json!(["mcp"]));

    // Authorization server metadata (DCR disabled by default => registration_endpoint omitted).
    let auth_meta = app.get("/.well-known/oauth-authorization-server").await;
    auth_meta.assert_ok();
    let doc: Value = auth_meta.json();
    assert_eq!(doc["issuer"], "https://brain.example.com");
    assert_eq!(
        doc["authorization_endpoint"],
        "https://brain.example.com/oauth/authorize"
    );
    assert_eq!(doc["token_endpoint"], "https://brain.example.com/oauth/token");
    assert!(doc.get("registration_endpoint").is_none());
    assert_eq!(doc["code_challenge_methods_supported"], json!(["S256"]));
    assert_eq!(
        doc["grant_types_supported"],
        json!(["authorization_code", "refresh_token"])
    );

    // Behind TLS-terminating proxy (e.g. Cloudflare Tunnel -> HTTP container), X-Forwarded-Proto preserves https://.
    let proxied = app
        .get("http://brain.example.com/.well-known/oauth-protected-resource/api/mcp")
        .header("x-forwarded-proto", "https")
        .await;
    proxied.assert_ok();
    assert_eq!(proxied.json()["resource"], "https://brain.example.com/api/mcp");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn full_pkce_oauth_flow_with_gemini_redirect_refresh_and_revocation(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    seed_note(&vault).await?;

    // Static Bearer Token backward-compatibility check.
    let ctx = app::testing::vault_context().await?;
    let (static_plain, static_hash) = ApiToken::generate_token();
    let static_token = create!(ApiToken {
        user_id: user.id,
        name: "cli-static",
        token_hash: &static_hash,
        abilities: json!(["mcp"]),
    })
    .await?;
    ApiTokenVault::grant(static_token.id, ctx.id(), None).await?;

    let static_mcp = app
        .post("/api/mcp")
        .token(&static_plain)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": {} }))
        .await;
    static_mcp.assert_ok();
    assert_eq!(
        static_mcp.json()["result"]["tools"].as_array().expect("tools").len(),
        23
    );

    // Register a confidential OAuth client via Web UI handler (`/oauth-clients`).
    app.post("/oauth-clients")
        .acting_as(&user)
        .form([("name", "Gemini Web"), ("redirect_uris", GEMINI_REDIRECT_URI)])
        .await
        .assert_redirect_to("/v/personal/integrations");

    // Confirm Integrations page exposes registered OAuth client and flash secret was generated.
    app.get("/v/personal/integrations")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Integrations/Index")
        .equals("oauth_allow_dcr", false)
        .has_count("oauth_clients", 1)
        .equals("oauth_clients.0.name", "Gemini Web");

    // Set a known secret for testing both client_secret_post and client_secret_basic.
    let (client_id, secret_pair) = OAuthClient::generate_credentials(true);
    let (client_secret, secret_hash) = secret_pair.expect("confidential secret");
    let created_client = create!(OAuthClient {
        user_id: user.id,
        name: "Gemini Web Test",
        client_id: &client_id,
        client_secret_hash: Some(secret_hash.as_str()),
        redirect_uris: json!([GEMINI_REDIRECT_URI]),
        is_dynamic: false,
    })
    .await?;

    let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk-verifier-123456";
    let challenge = pkce_challenge(verifier);
    let authorize_url = format!(
        "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri={GEMINI_REDIRECT_URI}&scope=mcp&state=gem_state_42&code_challenge={challenge}&code_challenge_method=S256&resource=https://brain.example.com/api/mcp"
    );

    // Unauthenticated user is redirected to /login.
    app.get(&authorize_url).await.assert_redirect_to("/login");

    // Authenticated user sees consent Inertia page.
    app.get(&authorize_url)
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("OAuth/Authorize")
        .equals("client_name", "Gemini Web Test")
        .equals("client_id", client_id.clone())
        .equals("redirect_uri", GEMINI_REDIRECT_URI)
        .equals("scope", "mcp");

    // Deny branch redirects with error=access_denied & preserves state.
    let deny_res = app
        .post("/oauth/authorize")
        .acting_as(&user)
        .form([
            ("client_id", client_id.as_str()),
            ("redirect_uri", GEMINI_REDIRECT_URI),
            ("decision", "deny"),
            ("scope", "mcp"),
            ("state", "gem_deny_9"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("resource", "https://brain.example.com/api/mcp"),
        ])
        .await;
    deny_res.assert_redirect();
    let deny_loc = deny_res.header("location").expect("deny location");
    assert!(deny_loc.starts_with(GEMINI_REDIRECT_URI));
    assert_eq!(extract_query_param(deny_loc, "error").as_deref(), Some("access_denied"));
    assert_eq!(extract_query_param(deny_loc, "state").as_deref(), Some("gem_deny_9"));

    // Approve branch redirects to Gemini redirect_uri with code + state.
    let approve_res = app
        .post("/oauth/authorize")
        .acting_as(&user)
        .form([
            ("client_id", client_id.as_str()),
            ("redirect_uri", GEMINI_REDIRECT_URI),
            ("decision", "approve"),
            ("scope", "mcp"),
            ("state", "gem_ok_77"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
            ("resource", "https://brain.example.com/api/mcp"),
        ])
        .await;
    approve_res.assert_redirect();
    let approve_loc = approve_res.header("location").expect("approve location");
    assert!(approve_loc.starts_with(GEMINI_REDIRECT_URI));
    let auth_code = extract_query_param(approve_loc, "code").expect("auth code in redirect");
    assert_eq!(extract_query_param(approve_loc, "state").as_deref(), Some("gem_ok_77"));

    // Exchange code via HTTP Basic auth (`client_secret_basic`) and PKCE verifier.
    let basic_auth = format!("Basic {}", STANDARD.encode(format!("{client_id}:{client_secret}")));
    let token_res = app
        .post("/oauth/token")
        .header("authorization", &basic_auth)
        .form([
            ("grant_type", "authorization_code"),
            ("code", auth_code.as_str()),
            ("redirect_uri", GEMINI_REDIRECT_URI),
            ("code_verifier", verifier),
            ("resource", "https://brain.example.com/api/mcp"),
        ])
        .await;
    token_res
        .assert_ok()
        .assert_header_contains("cache-control", "no-store");

    let token_json: Value = token_res.json();
    let access_token_1 = token_json["access_token"].as_str().expect("access_token 1").to_string();
    let refresh_token_1 = token_json["refresh_token"]
        .as_str()
        .expect("refresh_token 1")
        .to_string();
    assert_eq!(token_json["token_type"], "Bearer");
    assert_eq!(token_json["expires_in"], 3600);
    assert_eq!(token_json["scope"], "mcp");

    // Replaying the same authorization code fails with invalid_grant.
    let replay_res = app
        .post("/oauth/token")
        .header("authorization", &basic_auth)
        .form([
            ("grant_type", "authorization_code"),
            ("code", auth_code.as_str()),
            ("redirect_uri", GEMINI_REDIRECT_URI),
            ("code_verifier", verifier),
        ])
        .await;
    replay_res.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(replay_res.json()["error"], "invalid_grant");

    // Call /api/mcp using OAuth access_token_1.
    let mcp_ok = app
        .post("/api/mcp")
        .token(&access_token_1)
        .json(json!({ "jsonrpc": "2.0", "id": 10, "method": "tools/list", "params": {} }))
        .await;
    mcp_ok.assert_ok();
    assert_eq!(
        mcp_ok.json()["result"]["tools"].as_array().expect("tools array").len(),
        23
    );

    // Refresh token rotation (`client_secret_post`): rotates both access & refresh tokens.
    let refresh_res = app
        .post("/oauth/token")
        .form([
            ("grant_type", "refresh_token"),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("refresh_token", refresh_token_1.as_str()),
            ("resource", "https://brain.example.com/api/mcp"),
        ])
        .await;
    refresh_res.assert_ok();
    let rotated: Value = refresh_res.json();
    let access_token_2 = rotated["access_token"].as_str().expect("access_token 2").to_string();
    let refresh_token_2 = rotated["refresh_token"].as_str().expect("refresh_token 2").to_string();
    assert_ne!(access_token_1, access_token_2);
    assert_ne!(refresh_token_1, refresh_token_2);

    // Old access_token_1 and old refresh_token_1 no longer work.
    app.post("/api/mcp")
        .token(&access_token_1)
        .json(json!({ "jsonrpc": "2.0", "id": 11, "method": "tools/list", "params": {} }))
        .await
        .assert_unauthorized();

    let old_rt_res = app
        .post("/oauth/token")
        .header("authorization", &basic_auth)
        .form([
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token_1.as_str()),
        ])
        .await;
    old_rt_res.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(old_rt_res.json()["error"], "invalid_grant");

    // New access_token_2 works on /api/mcp.
    app.post("/api/mcp")
        .token(&access_token_2)
        .json(json!({ "jsonrpc": "2.0", "id": 12, "method": "tools/list", "params": {} }))
        .await
        .assert_ok();

    // Deleting the OAuth client revokes active access_token_2 & refresh_token_2 immediately.
    app.delete(format!("/oauth-clients/{}", created_client.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/v/personal/integrations");

    app.post("/api/mcp")
        .token(&access_token_2)
        .json(json!({ "jsonrpc": "2.0", "id": 13, "method": "tools/list", "params": {} }))
        .await
        .assert_unauthorized();

    assert!(
        OAuthRefreshToken::query()
            .filter(OAuthRefreshToken::oauth_client_id.eq(created_client.id))
            .get()
            .await?
            .is_empty()
    );

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn oauth_security_validations_block_pkce_redirect_secret_and_resource_attacks(
    app: Application,
) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let _ctx = app::testing::vault_context().await?;

    let (client_id, secret_pair) = OAuthClient::generate_credentials(true);
    let (client_secret, secret_hash) = secret_pair.expect("secret");
    create!(OAuthClient {
        user_id: user.id,
        name: "Strict Client",
        client_id: &client_id,
        client_secret_hash: Some(secret_hash.as_str()),
        redirect_uris: json!([GEMINI_REDIRECT_URI]),
        is_dynamic: false,
    })
    .await?;

    let verifier = "valid-pkce-verifier-string-with-at-least-43-characters";
    let challenge = pkce_challenge(verifier);

    // 1. Unregistered redirect_uri returns 400 directly (NO open redirect).
    let bad_redirect = app
        .get(format!(
            "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri=https://evil.example/cb&code_challenge={challenge}&code_challenge_method=S256"
        ))
        .acting_as(&user)
        .await;
    bad_redirect.assert_status(StatusCode::BAD_REQUEST);

    // 2. Mismatched RFC 8707 resource indicator redirects with error=invalid_target.
    let bad_resource = app
        .get(format!(
            "/oauth/authorize?response_type=code&client_id={client_id}&redirect_uri={GEMINI_REDIRECT_URI}&code_challenge={challenge}&code_challenge_method=S256&resource=https://attacker.example/api/mcp"
        ))
        .acting_as(&user)
        .await;
    bad_resource.assert_redirect();
    assert_eq!(
        extract_query_param(bad_resource.header("location").expect("loc"), "error").as_deref(),
        Some("invalid_target")
    );

    // Issue valid code for remaining negative token endpoint tests.
    let approve_res = app
        .post("/oauth/authorize")
        .acting_as(&user)
        .form([
            ("client_id", client_id.as_str()),
            ("redirect_uri", GEMINI_REDIRECT_URI),
            ("decision", "approve"),
            ("scope", "mcp"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ])
        .await;
    let code = extract_query_param(approve_res.header("location").expect("loc"), "code").expect("code");

    // 3. Wrong client_secret -> 401 invalid_client.
    let bad_secret = app
        .post("/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("client_id", client_id.as_str()),
            ("client_secret", "wrong-secret"),
            ("code", code.as_str()),
            ("redirect_uri", GEMINI_REDIRECT_URI),
            ("code_verifier", verifier),
        ])
        .await;
    bad_secret.assert_unauthorized();
    assert_eq!(bad_secret.json()["error"], "invalid_client");

    // 4. Wrong PKCE code_verifier -> 400 invalid_grant.
    let bad_pkce = app
        .post("/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("client_id", client_id.as_str()),
            ("client_secret", client_secret.as_str()),
            ("code", code.as_str()),
            ("redirect_uri", GEMINI_REDIRECT_URI),
            ("code_verifier", "wrong-pkce-verifier-with-sufficient-length-43chars"),
        ])
        .await;
    bad_pkce.assert_status(StatusCode::BAD_REQUEST);
    assert_eq!(bad_pkce.json()["error"], "invalid_grant");

    // 5. DCR rejected when OAUTH_ALLOW_DCR=false.
    let dcr_disabled = app
        .post("/oauth/register")
        .json(json!({
            "client_name": "Blocked Dynamic Client",
            "redirect_uris": [GEMINI_REDIRECT_URI],
        }))
        .await;
    dcr_disabled.assert_forbidden();

    Ok(())
}

#[laravel::test(app = dcr_enabled_app)]
async fn dcr_endpoint_works_when_explicitly_enabled(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let _ctx = app::testing::vault_context().await?;

    let meta = app.get("/.well-known/oauth-authorization-server").await;
    meta.assert_ok();
    assert_eq!(
        meta.json()["registration_endpoint"],
        "https://brain.example.com/oauth/register"
    );

    // Insecure http://non-localhost redirect URI is rejected.
    app.post("/oauth/register")
        .json(json!({
            "client_name": "Insecure Client",
            "redirect_uris": ["http://evil.example.com/callback"],
        }))
        .await
        .assert_status(StatusCode::BAD_REQUEST);

    // Valid public PKCE client registration succeeds.
    let created = app
        .post("/oauth/register")
        .json(json!({
            "client_name": "MCP Inspector",
            "redirect_uris": ["http://127.0.0.1:6274/oauth/callback"],
            "token_endpoint_auth_method": "none",
        }))
        .await;
    created.assert_status(StatusCode::CREATED);
    let doc: Value = created.json();
    let dyn_client_id = doc["client_id"].as_str().expect("dynamic client_id").to_string();
    assert!(doc.get("client_secret").is_none());

    // Public PKCE client can complete authorize + token exchange without client_secret.
    let verifier = "public-pkce-client-verifier-at-least-43-characters-long";
    let challenge = pkce_challenge(verifier);
    let approve = app
        .post("/oauth/authorize")
        .acting_as(&user)
        .form([
            ("client_id", dyn_client_id.as_str()),
            ("redirect_uri", "http://127.0.0.1:6274/oauth/callback"),
            ("decision", "approve"),
            ("code_challenge", challenge.as_str()),
            ("code_challenge_method", "S256"),
        ])
        .await;
    let code = extract_query_param(approve.header("location").expect("loc"), "code").expect("code");

    let token_res = app
        .post("/oauth/token")
        .form([
            ("grant_type", "authorization_code"),
            ("client_id", dyn_client_id.as_str()),
            ("code", code.as_str()),
            ("redirect_uri", "http://127.0.0.1:6274/oauth/callback"),
            ("code_verifier", verifier),
        ])
        .await;
    token_res.assert_ok();
    let access_token = token_res.json()["access_token"]
        .as_str()
        .expect("access token")
        .to_string();

    app.post("/api/mcp")
        .token(&access_token)
        .json(json!({ "jsonrpc": "2.0", "id": 99, "method": "tools/list", "params": {} }))
        .await
        .assert_ok();

    Ok(())
}
