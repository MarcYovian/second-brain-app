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

    // tools/list -> exact 23 tools with valid schemas
    let list_res = mcp_call(&app, &mcp_token, 8, "tools/list", json!({})).await;
    let tools = list_res["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 23);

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
        "get_backlinks",
        "get_outlinks",
        "rebuild_search_index",
        "capture_inbox_note",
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
