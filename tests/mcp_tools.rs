use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use app::config::VaultConfig;
use app::jobs::RebuildIndex;
use app::models::{ApiToken, ApiTokenVault, User};
use app::vault::{Vault, VaultError};
use laravel::http::StatusCode;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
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

async fn create_token(user: &User, name: &str, abilities: Value) -> laravel::Result<String> {
    let ctx = app::testing::vault_context().await?;
    let (plain, hash) = ApiToken::generate_token();
    let token = create!(ApiToken {
        user_id: user.id,
        name,
        token_hash: &hash,
        abilities,
    })
    .await?;
    ApiTokenVault::grant(token.id, ctx.id(), None).await?;
    Ok(plain)
}

async fn mcp_call(app: &Application, token: &str, id: i64, method: &str, params: Value) -> Value {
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

async fn call_tool(app: &Application, token: &str, id: i64, name: &str, arguments: Value) -> Value {
    mcp_call(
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

fn parse_tool_result_json(rpc: &Value) -> Value {
    assert!(rpc.get("error").is_none(), "unexpected rpc error: {rpc}");
    assert_eq!(rpc["result"]["isError"], json!(false), "unexpected tool error: {rpc}");
    let text = rpc["result"]["content"][0]["text"].as_str().expect("tool content text");
    serde_json::from_str(text).expect("valid JSON in tool result text")
}

fn run_git_cmd(cwd: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("spawn git");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

#[laravel::test(app = isolated_vault_app)]
async fn mcp_auth_protocol_and_tool_list_contract(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let mcp_token = create_token(&user, "mcp", json!(["mcp"])).await?;
    let capture_token = create_token(&user, "capture", json!(["capture"])).await?;

    // Unauthenticated -> 401
    app.post("/api/mcp")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_unauthorized();

    // Query parameter token -> 401 (header-only auth)
    app.post(format!("/api/mcp?token={mcp_token}"))
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_unauthorized();

    // Capture-only token -> 403
    app.post("/api/mcp")
        .token(&capture_token)
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_forbidden();

    // GET /api/mcp -> 405 Method Not Allowed
    app.get("/api/mcp")
        .token(&mcp_token)
        .await
        .assert_status(StatusCode::METHOD_NOT_ALLOWED)
        .assert_header("allow", "POST");

    // Invalid JSON -> -32700 Parse error
    let parse_err = app
        .post("/api/mcp")
        .token(&mcp_token)
        .header("content-type", "application/json")
        .body("{not-json")
        .await;
    parse_err.assert_ok();
    assert_eq!(parse_err.json()["error"]["code"], -32700);

    // initialize (negotiates supported version, defaults to 2025-03-26)
    let init_res = mcp_call(
        &app,
        &mcp_token,
        1,
        "initialize",
        json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1.0" } }),
    )
    .await;
    assert_eq!(init_res["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init_res["result"]["capabilities"]["tools"]["listChanged"], false);
    assert_eq!(init_res["result"]["serverInfo"]["name"], "second-brain:personal");
    assert!(
        init_res["result"]["instructions"]
            .as_str()
            .unwrap_or_default()
            .contains("Vault: Personal (personal).")
    );

    let fallback_init = mcp_call(
        &app,
        &mcp_token,
        2,
        "initialize",
        json!({ "protocolVersion": "1999-01-01" }),
    )
    .await;
    assert_eq!(fallback_init["result"]["protocolVersion"], "2025-03-26");

    // notifications/initialized (no id) -> 202 Accepted with empty body
    let notif = app
        .post("/api/mcp")
        .token(&mcp_token)
        .json(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await;
    notif.assert_status(StatusCode::ACCEPTED);
    assert!(notif.text().is_empty());

    // ping -> {}
    let ping_res = mcp_call(&app, &mcp_token, 3, "ping", json!({})).await;
    assert_eq!(ping_res["result"], json!({}));

    // Unknown JSON-RPC method -> -32601
    let unknown_method = mcp_call(&app, &mcp_token, 4, "resources/list", json!({})).await;
    assert_eq!(unknown_method["error"]["code"], -32601);

    // Unknown tool & invalid params -> -32602
    let unknown_tool = call_tool(&app, &mcp_token, 5, "nonexistent_tool", json!({})).await;
    assert_eq!(unknown_tool["error"]["code"], -32602);

    let missing_param = call_tool(&app, &mcp_token, 6, "get_file_contents", json!({})).await;
    assert_eq!(missing_param["error"]["code"], -32602);

    let wrong_type = call_tool(
        &app,
        &mcp_token,
        7,
        "list_files_in_vault",
        json!({ "recursive": "yes" }),
    )
    .await;
    assert_eq!(wrong_type["error"]["code"], -32602);

    // tools/list -> exact 26 tools (23 baseline + 3 additive) with valid schemas
    let list_res = mcp_call(&app, &mcp_token, 8, "tools/list", json!({})).await;
    let tools = list_res["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 26);

    let actual_names: BTreeSet<&str> = tools
        .iter()
        .map(|t| {
            assert_eq!(t["inputSchema"]["type"], "object");
            assert!(t["inputSchema"]["properties"].is_object());
            assert!(t["inputSchema"]["required"].is_array());
            t["name"].as_str().expect("tool name")
        })
        .collect();

    let expected_names: BTreeSet<&str> = [
        "list_files_in_vault",
        "list_files_in_dir",
        "get_file_contents",
        "batch_get_file_contents",
        "get_frontmatter",
        "put_content",
        "append_content",
        "patch_content",
        "delete_file",
        "move_file",
        "create_dir",
        "git_sync",
        "simple_search",
        "complex_search",
        "search_by_tag",
        "get_periodic_note",
        "get_recent_periodic_notes",
        "get_recent_changes",
        "hybrid_search",
        "recall_context",
        "get_backlinks",
        "get_outlinks",
        "rebuild_search_index",
        "lint_vault",
        "capture_inbox_note",
        "save_session_note",
    ]
    .into_iter()
    .collect();

    assert_eq!(actual_names, expected_names);
    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn mcp_all_23_tools_work_end_to_end(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let token = create_token(&user, "mcp", json!(["mcp"])).await?;

    // 1. create_dir
    let dir_res = parse_tool_result_json(
        &call_tool(&app, &token, 1, "create_dir", json!({ "dir_path": "02_wiki/concepts" })).await,
    );
    assert_eq!(dir_res["path"], "02_wiki/concepts");
    assert_eq!(dir_res["created"], true);

    // 2. put_content
    let rust_md = "---\ntitle: Rust Language\ntags:\n  - rust\n  - notes/systems\nstatus: active\n---\n\n# Overview\nRust guarantees memory safety without garbage collection.\n";
    let put_res = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            2,
            "put_content",
            json!({ "file_path": "02_wiki/concepts/rust.md", "content": rust_md, "overwrite": true }),
        )
        .await,
    );
    assert_eq!(put_res["written"], true);

    // Overwrite false rejects existing file with isError: true
    let overwrite_err = call_tool(
        &app,
        &token,
        3,
        "put_content",
        json!({ "file_path": "02_wiki/concepts/rust.md", "content": "nope", "overwrite": false }),
    )
    .await;
    assert_eq!(overwrite_err["result"]["isError"], true);

    // Second note linking to rust.md
    let obsidian_md = "---\ntitle: Obsidian Graph\ntags:\n  - notes/graph\nstatus: active\n---\n\n# Links\nSee [[rust]] for details on ownership.\n";
    parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            4,
            "put_content",
            json!({ "file_path": "02_wiki/concepts/obsidian.md", "content": obsidian_md }),
        )
        .await,
    );

    // 3. append_content
    let append_res = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            5,
            "append_content",
            json!({ "file_path": "02_wiki/concepts/rust.md", "content": "\n## Borrow Checker\nChecks lifetimes at compile time." }),
        )
        .await,
    );
    assert_eq!(append_res["appended"], true);

    // 4. patch_content
    let patch_res = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            6,
            "patch_content",
            json!({
                "file_path": "02_wiki/concepts/rust.md",
                "target": "## Borrow Checker",
                "content": "Prevents data races.",
                "mode": "append_to_section"
            }),
        )
        .await,
    );
    assert_eq!(patch_res["patched"], true);

    // 5. list_files_in_vault
    let list_vault = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            7,
            "list_files_in_vault",
            json!({ "recursive": true, "extension": "md" }),
        )
        .await,
    );
    let vault_files = list_vault.as_array().expect("files array");
    assert_eq!(vault_files.len(), 2);

    // 6. list_files_in_dir
    let list_dir = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            8,
            "list_files_in_dir",
            json!({ "dir_path": "02_wiki/concepts" }),
        )
        .await,
    );
    assert_eq!(list_dir.as_array().expect("dir array").len(), 2);

    // 7. get_file_contents (success + path traversal -> isError: true)
    let read_rpc = call_tool(
        &app,
        &token,
        9,
        "get_file_contents",
        json!({ "file_path": "02_wiki/concepts/rust.md" }),
    )
    .await;
    assert_eq!(read_rpc["result"]["isError"], false);
    let content_text = read_rpc["result"]["content"][0]["text"].as_str().unwrap();
    assert!(content_text.contains("Prevents data races."));

    let traversal_rpc = call_tool(
        &app,
        &token,
        10,
        "get_file_contents",
        json!({ "file_path": "../etc/passwd" }),
    )
    .await;
    assert!(traversal_rpc.get("error").is_none());
    assert_eq!(traversal_rpc["result"]["isError"], true);

    // 8. batch_get_file_contents
    let batch = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            11,
            "batch_get_file_contents",
            json!({ "file_paths": ["02_wiki/concepts/rust.md", "missing.md"] }),
        )
        .await,
    );
    assert_eq!(batch[0]["path"], "02_wiki/concepts/rust.md");
    assert!(batch[0]["content"].as_str().unwrap().contains("Rust guarantees"));
    assert!(batch[1]["error"].is_string());

    // 9. get_frontmatter
    let fm = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            12,
            "get_frontmatter",
            json!({ "file_path": "02_wiki/concepts/obsidian.md" }),
        )
        .await,
    );
    assert_eq!(fm["has_frontmatter"], true);
    assert_eq!(fm["frontmatter"]["title"], "Obsidian Graph");
    assert_eq!(fm["frontmatter"]["status"], "active");

    // 10. rebuild_search_index (inline background: false, then queued background: true)
    let inline_rebuild = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            13,
            "rebuild_search_index",
            json!({ "force": true, "background": false }),
        )
        .await,
    );
    assert_eq!(inline_rebuild["background"], false);
    assert_eq!(inline_rebuild["summary"]["indexed"], 2);
    assert_eq!(inline_rebuild["summary"]["links"], 1);

    {
        let fake_queue = queue::fake();
        let queued_rebuild = parse_tool_result_json(
            &call_tool(
                &app,
                &token,
                14,
                "rebuild_search_index",
                json!({ "force": false, "background": true }),
            )
            .await,
        );
        assert_eq!(queued_rebuild["queued"], true);
        fake_queue.assert_pushed_where::<RebuildIndex>(|job| !job.force);
    }

    // 11. simple_search
    let simple = parse_tool_result_json(
        &call_tool(&app, &token, 15, "simple_search", json!({ "query": "Borrow Checker" })).await,
    );
    assert_eq!(simple[0]["path"], "02_wiki/concepts/rust.md");

    // 12. complex_search
    let complex = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            16,
            "complex_search",
            json!({
                "filter_logic": {
                    "path_glob": "02_wiki/**",
                    "frontmatter": { "status": "active" }
                },
                "max_results": 10
            }),
        )
        .await,
    );
    assert_eq!(complex.as_array().unwrap().len(), 2);

    // 13. search_by_tag
    let tagged = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            17,
            "search_by_tag",
            json!({ "tag": "notes", "include_nested": true }),
        )
        .await,
    );
    assert_eq!(tagged.as_array().unwrap().len(), 2);

    // 14. hybrid_search
    let hybrid = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            18,
            "hybrid_search",
            json!({ "query": "memory safety", "limit": 5, "alpha": 0.5 }),
        )
        .await,
    );
    assert!(!hybrid.as_array().unwrap().is_empty());

    // 15. get_backlinks & 16. get_outlinks
    let backlinks = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            19,
            "get_backlinks",
            json!({ "file_path": "02_wiki/concepts/rust.md" }),
        )
        .await,
    );
    assert_eq!(backlinks.as_array().unwrap().len(), 1);
    assert_eq!(backlinks[0]["source_path"], "02_wiki/concepts/obsidian.md");

    let outlinks = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            20,
            "get_outlinks",
            json!({ "file_path": "02_wiki/concepts/obsidian.md" }),
        )
        .await,
    );
    assert_eq!(outlinks.as_array().unwrap().len(), 1);
    assert_eq!(outlinks[0]["resolved_path"], "02_wiki/concepts/rust.md");

    // 17. get_periodic_note & 18. get_recent_periodic_notes
    vault.write_atomic("03_daily/2026-12-12.md", "# Daily 2026-12-12\n- Focus", true)?;
    vault.write_atomic("03_daily/2026-12-11.md", "# Daily 2026-12-11\n- Review", true)?;

    let periodic = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            21,
            "get_periodic_note",
            json!({ "period_type": "daily", "date_str": "2026-12-12" }),
        )
        .await,
    );
    assert_eq!(periodic["path"], "03_daily/2026-12-12.md");
    assert!(periodic["content"].as_str().unwrap().contains("Focus"));

    let bad_periodic = call_tool(
        &app,
        &token,
        22,
        "get_periodic_note",
        json!({ "period_type": "hourly", "date_str": "2026-12-12" }),
    )
    .await;
    assert_eq!(bad_periodic["result"]["isError"], true);

    let recent_periodic = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            23,
            "get_recent_periodic_notes",
            json!({ "period_type": "daily", "limit": 5 }),
        )
        .await,
    );
    let periodic_list = recent_periodic.as_array().unwrap();
    assert_eq!(periodic_list.len(), 2);
    assert_eq!(periodic_list[0]["name"], "2026-12-12.md");

    // 19. get_recent_changes
    let recent = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            24,
            "get_recent_changes",
            json!({ "limit": 10, "days": 7 }),
        )
        .await,
    );
    assert!(!recent.as_array().unwrap().is_empty());

    // 20. capture_inbox_note
    let captured = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            25,
            "capture_inbox_note",
            json!({ "title": "MCP Inbox Idea", "text": "Captured via MCP.", "tags": ["mcp", "#inbox"] }),
        )
        .await,
    );
    let captured_path = captured["path"].as_str().expect("captured path").to_string();
    assert!(captured_path.starts_with("00_raw/inbox/"));
    assert!(vault.read_file(&captured_path)?.contains("Captured via MCP."));

    // 21. move_file
    let moved = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            26,
            "move_file",
            json!({ "source_path": captured_path, "target_path": "00_raw/moved-idea.md" }),
        )
        .await,
    );
    assert_eq!(moved["moved"], true);
    assert!(matches!(vault.read_file(&captured_path), Err(VaultError::NotFound(_))));
    assert!(vault.read_file("00_raw/moved-idea.md")?.contains("Captured via MCP."));

    // 22. delete_file (soft delete, then permanent delete)
    let soft_del = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            27,
            "delete_file",
            json!({ "file_path": "00_raw/moved-idea.md", "permanent": false }),
        )
        .await,
    );
    assert_eq!(soft_del["deleted"], true);
    assert!(
        soft_del["trash_path"]
            .as_str()
            .unwrap()
            .starts_with("04_archive/trash/")
    );

    let perm_del = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            28,
            "delete_file",
            json!({ "file_path": "03_daily/2026-12-11.md", "permanent": true }),
        )
        .await,
    );
    assert_eq!(perm_del["deleted"], true);
    assert!(perm_del["trash_path"].is_null());

    // 23. git_sync: fails gracefully with isError: true when not a git repo, succeeds when git repo has no remote
    let no_git_res = call_tool(&app, &token, 29, "git_sync", json!({})).await;
    assert_eq!(no_git_res["result"]["isError"], true);

    run_git_cmd(vault.root(), &["init", "-b", "main"]);
    let git_res = parse_tool_result_json(&call_tool(&app, &token, 30, "git_sync", json!({})).await);
    assert_eq!(git_res["committed"], true);
    assert_eq!(git_res["pushed"], false);
    assert!(git_res["summary"].as_str().unwrap().contains("no remote configured"));

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn mcp_initialize_instructions_and_recall_context(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let token = create_token(&user, "mcp", json!(["mcp"])).await?;

    // 1. Missing AGENTS.md falls back cleanly and mentions recall_context.
    let init_fallback = mcp_call(&app, &token, 1, "initialize", json!({})).await;
    let fallback_text = init_fallback["result"]["instructions"].as_str().unwrap();
    assert!(fallback_text.contains("recall_context"));
    assert!(fallback_text.chars().count() <= 2000);

    // 2. Oversized AGENTS.md is truncated cleanly to <= 2000 chars.
    let huge_agents = format!("# Vault Rules\n{}", "- Rule line for agents.\n".repeat(150));
    vault.write_atomic("AGENTS.md", &huge_agents, true)?;
    let init_trunc = mcp_call(&app, &token, 2, "initialize", json!({})).await;
    let trunc_text = init_trunc["result"]["instructions"].as_str().unwrap();
    assert!(trunc_text.contains("Vault Rules"));
    assert!(trunc_text.contains("truncated"));
    assert!(trunc_text.chars().count() <= 2000);

    // 3. recall_context returns ACTIVE_STATE.md, recent handoffs, and optional topic hits in one call.
    vault.write_atomic("ACTIVE_STATE.md", "# Active Focus\nShip memory upgrades.\n", true)?;
    vault.write_atomic(
        "02_wiki/vector-search.md",
        "---\ntitle: Vector Search\ntags: [search]\nstatus: active\n---\n# Hybrid\nPgvector hybrid search notes.\n",
        true,
    )?;

    let saved = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            3,
            "save_session_note",
            json!({
                "kind": "handoff",
                "title": "Search Precision Handoff",
                "problem": "Archived notes polluted search results.",
                "failed_attempts": ["Tried filtering inside SQL without filterable mark"],
                "resolution": "Over-fetch and filter in Rust with HybridSearchOptions.",
                "project_slug": "second-brain",
                "related_files": ["src/vault/search.rs"],
                "tags": ["search"],
                "expires_at": "2027-06-01"
            }),
        )
        .await,
    );
    let saved_path = saved["path"].as_str().unwrap();
    assert!(saved_path.starts_with("01_projects/second-brain/handoffs/"));
    assert!(saved["content_hash"].as_str().unwrap().len() == 64);

    // Index disk files before calling recall_context.
    call_tool(
        &app,
        &token,
        4,
        "rebuild_search_index",
        json!({ "force": false, "background": false }),
    )
    .await;

    let brief_no_topic = parse_tool_result_json(&call_tool(&app, &token, 5, "recall_context", json!({})).await);
    assert!(
        brief_no_topic["active_state"]
            .as_str()
            .unwrap()
            .contains("Ship memory upgrades")
    );
    assert_eq!(brief_no_topic["recent_handoffs"].as_array().unwrap().len(), 1);
    assert!(brief_no_topic["topic_hits"].as_array().unwrap().is_empty());

    let brief_with_topic =
        parse_tool_result_json(&call_tool(&app, &token, 6, "recall_context", json!({ "topic": "pgvector" })).await);
    assert!(!brief_with_topic["topic_hits"].as_array().unwrap().is_empty());
    assert_eq!(brief_with_topic["topic_hits"][0]["path"], "02_wiki/vector-search.md");

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn mcp_session_note_validation_optimistic_concurrency_and_lint_vault(app: Application) -> laravel::Result<()> {
    let (_vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let token = create_token(&user, "mcp", json!(["mcp"])).await?;

    // Unscoped lesson saves under 00_raw/handoffs/.
    let lesson = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            1,
            "save_session_note",
            json!({
                "kind": "lesson",
                "title": "ONNX AVX2 Pitfall",
                "problem": "Homelab CPU lacks AVX2.",
                "failed_attempts": ["Default ort feature crashed with SIGILL"],
                "resolution": "Use ort-load-dynamic with ORT_DYLIB_PATH."
            }),
        )
        .await,
    );
    assert!(lesson["path"].as_str().unwrap().starts_with("00_raw/handoffs/"));

    // Path-traversal project_slug and invalid expires_at are rejected cleanly.
    let bad_slug = call_tool(
        &app,
        &token,
        2,
        "save_session_note",
        json!({
            "kind": "handoff",
            "title": "Bad Slug",
            "problem": "p",
            "resolution": "r",
            "project_slug": "../escape"
        }),
    )
    .await;
    assert_eq!(bad_slug["result"]["isError"], true);

    let bad_date = call_tool(
        &app,
        &token,
        3,
        "save_session_note",
        json!({
            "kind": "handoff",
            "title": "Bad Date",
            "problem": "p",
            "resolution": "r",
            "expires_at": "12-31-2026"
        }),
    )
    .await;
    assert_eq!(bad_date["result"]["isError"], true);

    // Optimistic concurrency: put_content returns content_hash; get_file_contents defaults to plain string,
    // and include_hash: true returns { path, content, content_hash }.
    let created = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            4,
            "put_content",
            json!({
                "file_path": "02_wiki/concurrent.md",
                "content": "---\ntitle: Concurrent\ntags: [test]\nstatus: superseded\nexpires_at: \"2020-01-01\"\n---\n# Section\nVersion 1\n"
            }),
        )
        .await,
    );
    let v1_hash = created["content_hash"].as_str().unwrap().to_string();

    let plain_read = call_tool(
        &app,
        &token,
        5,
        "get_file_contents",
        json!({ "file_path": "02_wiki/concurrent.md" }),
    )
    .await;
    assert!(
        plain_read["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Version 1")
    );

    let hashed_read = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            6,
            "get_file_contents",
            json!({ "file_path": "02_wiki/concurrent.md", "include_hash": true }),
        )
        .await,
    );
    assert_eq!(hashed_read["content_hash"], v1_hash);

    // Stale expected_hash on put_content and patch_content fails with conflict.
    let stale_put = call_tool(
        &app,
        &token,
        7,
        "put_content",
        json!({
            "file_path": "02_wiki/concurrent.md",
            "content": "overwritten",
            "expected_hash": "0000000000000000000000000000000000000000000000000000000000000000"
        }),
    )
    .await;
    assert_eq!(stale_put["result"]["isError"], true);
    assert!(
        stale_put["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("conflict")
    );

    let missing_file_put = call_tool(
        &app,
        &token,
        8,
        "put_content",
        json!({
            "file_path": "02_wiki/does-not-exist.md",
            "content": "new",
            "expected_hash": v1_hash
        }),
    )
    .await;
    assert_eq!(missing_file_put["result"]["isError"], true);

    // Stale expected_hash on patch_content also fails with conflict and leaves disk untouched.
    let stale_patch = call_tool(
        &app,
        &token,
        9,
        "patch_content",
        json!({
            "file_path": "02_wiki/concurrent.md",
            "target": "Section",
            "content": "Should Not Be Written",
            "mode": "append_to_section",
            "expected_hash": "0000000000000000000000000000000000000000000000000000000000000000"
        }),
    )
    .await;
    assert_eq!(stale_patch["result"]["isError"], true);
    assert!(
        stale_patch["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("conflict")
    );
    let after_stale_patch = call_tool(
        &app,
        &token,
        10,
        "get_file_contents",
        json!({ "file_path": "02_wiki/concurrent.md" }),
    )
    .await;
    assert!(
        !after_stale_patch["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Should Not Be Written")
    );

    // Matching expected_hash succeeds on patch_content and returns a fresh hash.
    let patched = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            11,
            "patch_content",
            json!({
                "file_path": "02_wiki/concurrent.md",
                "target": "Section",
                "content": "Version 2",
                "mode": "append_to_section",
                "expected_hash": v1_hash
            }),
        )
        .await,
    );
    assert_eq!(patched["patched"], true);
    assert_ne!(patched["content_hash"].as_str().unwrap(), v1_hash);

    // Index and call read-only lint_vault tool.
    call_tool(
        &app,
        &token,
        12,
        "rebuild_search_index",
        json!({ "force": false, "background": false }),
    )
    .await;
    let lint_report = parse_tool_result_json(&call_tool(&app, &token, 13, "lint_vault", json!({})).await);
    assert!(
        lint_report["expired_notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item[0] == "02_wiki/concurrent.md")
    );
    assert!(
        lint_report["superseded_active_notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item == "02_wiki/concurrent.md")
    );

    Ok(())
}

#[laravel::test(app = isolated_vault_app)]
async fn mcp_hybrid_search_filters_dedupe_and_metadata_contract(app: Application) -> laravel::Result<()> {
    let (vault, _guard) = test_vault();
    let user = User::factory().create().await?;
    let token = create_token(&user, "mcp", json!(["mcp"])).await?;

    vault.write_atomic(
        "01_projects/api/guide.md",
        "---\ntitle: API Guide\ntags:\n  - backend/rust\nstatus: active\n---\n# Part 1\nQuantumRouter handles HTTP.\n\n# Part 2\nQuantumRouter validates tokens.\n",
        true,
    )?;
    vault.write_atomic(
        "02_wiki/old-router.md",
        "---\ntitle: Old Router\ntags:\n  - backend\nstatus: superseded\n---\n# Legacy\nQuantumRouter legacy design.\n",
        true,
    )?;
    vault.write_atomic(
        "04_archive/archived-router.md",
        "---\ntitle: Archived Router\ntags:\n  - backend\nstatus: archived\n---\n# Archive\nQuantumRouter archive entry.\n",
        true,
    )?;

    call_tool(
        &app,
        &token,
        1,
        "rebuild_search_index",
        json!({ "force": false, "background": false }),
    )
    .await;

    // Default call: excludes archive & superseded, dedupes multi-section note, returns modified_at/tags/status.
    let default_hits = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            2,
            "hybrid_search",
            json!({ "query": "QuantumRouter", "alpha": 0.0, "limit": 10 }),
        )
        .await,
    );
    let default_arr = default_hits.as_array().expect("hits array");
    assert_eq!(default_arr.len(), 1);
    assert_eq!(default_arr[0]["path"], "01_projects/api/guide.md");
    assert!(default_arr[0]["modified_at"].is_string());
    assert_eq!(default_arr[0]["status"], "active");
    assert!(
        default_arr[0]["tags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t == "backend/rust")
    );

    // Explicit filter overrides: include archive, include all statuses, disable dedupe.
    let expanded_hits = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            3,
            "hybrid_search",
            json!({
                "query": "QuantumRouter",
                "alpha": 0.0,
                "limit": 10,
                "exclude_archive": false,
                "exclude_statuses": [],
                "dedupe_by_note": false,
                "recency_boost": true
            }),
        )
        .await,
    );
    let expanded_arr = expanded_hits.as_array().expect("expanded hits");
    assert!(expanded_arr.len() >= 4);

    // Folder + tag + modified_within_days filter narrows strictly to matching active note.
    let scoped_hits = parse_tool_result_json(
        &call_tool(
            &app,
            &token,
            4,
            "hybrid_search",
            json!({
                "query": "QuantumRouter",
                "alpha": 0.0,
                "folder": "01_projects/api",
                "tag": "backend",
                "modified_within_days": 7
            }),
        )
        .await,
    );
    let scoped_arr = scoped_hits.as_array().expect("scoped hits");
    assert_eq!(scoped_arr.len(), 1);
    assert_eq!(scoped_arr[0]["path"], "01_projects/api/guide.md");

    Ok(())
}
