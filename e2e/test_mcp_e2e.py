from __future__ import annotations

import concurrent.futures
import json
import os
import time

import anyio
import httpx
import pytest
from mcp import ClientSession
from mcp.client.streamable_http import streamablehttp_client

EXPECTED_MCP_TOOLS = {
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
}


def _first_text(result: object) -> str:
    content = getattr(result, "content", None) or []
    assert len(content) > 0, "Expected non-empty MCP tool response content"
    text = getattr(content[0], "text", None)
    assert isinstance(text, str), "Expected text content item in MCP tool response"
    return text


def _vault_slug_a() -> str:
    return os.environ.get("E2E_MCP_SLUG_A", "personal").strip() or "personal"


def _vault_slug_b() -> str:
    return os.environ.get("E2E_MCP_SLUG_B", "kantor").strip() or "kantor"


def _token_a(mcp_token: str) -> str:
    return os.environ.get("E2E_MCP_TOKEN_A", "").strip() or mcp_token


def _token_b() -> str:
    return os.environ.get("E2E_MCP_TOKEN_B", "").strip()


def test_mcp_auth_and_method_enforcement(base_url: str, mcp_token: str) -> None:
    slug_a = _vault_slug_a()
    token_a = _token_a(mcp_token)
    mcp_url = f"{base_url}/api/v/{slug_a}/mcp"
    probe_payload = {
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-03-26",
            "capabilities": {},
            "clientInfo": {"name": "e2e-probe", "version": "1.0.0"},
        },
    }

    with httpx.Client(timeout=15.0) as client:
        unauth_resp = client.post(mcp_url, json=probe_payload)
        assert unauth_resp.status_code == 401
        www_auth = unauth_resp.headers.get("www-authenticate", "")
        assert f"/.well-known/oauth-protected-resource/api/v/{slug_a}/mcp" in www_auth

        query_token_resp = client.post(
            mcp_url,
            params={"token": token_a},
            json=probe_payload,
        )
        assert query_token_resp.status_code == 401

        get_resp = client.get(
            mcp_url,
            headers={"Authorization": f"Bearer {token_a}"},
        )
        assert get_resp.status_code == 405


def test_mcp_sdk_streamable_http_tools_lifecycle(base_url: str, mcp_token: str) -> None:
    slug_a = _vault_slug_a()
    token_a = _token_a(mcp_token)
    mcp_url = f"{base_url}/api/v/{slug_a}/mcp"
    headers = {"Authorization": f"Bearer {token_a}"}
    ts = int(time.time() * 1000)

    async def _run() -> None:
        captured_path: str | None = None
        async with streamablehttp_client(url=mcp_url, headers=headers, timeout=30.0) as (
            read_stream,
            write_stream,
            _get_session_id,
        ):
            async with ClientSession(read_stream, write_stream) as session:
                init_result = await session.initialize()
                assert init_result.serverInfo.name == f"second-brain:{slug_a}"

                tools_result = await session.list_tools()
                tool_names = {tool.name for tool in tools_result.tools}
                assert len(tools_result.tools) == 23
                assert tool_names == EXPECTED_MCP_TOOLS

                try:
                    list_res = await session.call_tool(
                        "list_files_in_vault",
                        {"recursive": True, "extension": "md"},
                    )
                    assert list_res.isError is False
                    vault_files = json.loads(_first_text(list_res))
                    assert isinstance(vault_files, list)

                    capture_res = await session.call_tool(
                        "capture_inbox_note",
                        {
                            "title": f"E2E MCP Capture {ts}",
                            "text": f"## Notes\nInitial captured body {ts}\n",
                            "tags": ["e2e", "mcp"],
                        },
                    )
                    assert capture_res.isError is False
                    capture_payload = json.loads(_first_text(capture_res))
                    captured_path = capture_payload["path"]
                    assert isinstance(captured_path, str) and captured_path.startswith("00_raw/inbox/")

                    read_res = await session.call_tool(
                        "get_file_contents",
                        {"file_path": captured_path},
                    )
                    assert read_res.isError is False
                    assert f"Initial captured body {ts}" in _first_text(read_res)

                    patch_res = await session.call_tool(
                        "patch_content",
                        {
                            "file_path": captured_path,
                            "target": "Notes",
                            "content": f"Patched line {ts}",
                            "mode": "append_to_section",
                        },
                    )
                    assert patch_res.isError is False

                    read_patched_res = await session.call_tool(
                        "get_file_contents",
                        {"file_path": captured_path},
                    )
                    assert read_patched_res.isError is False
                    assert f"Patched line {ts}" in _first_text(read_patched_res)

                    search_query = "Rust"
                    if vault_files and not any("rust" in path.lower() for path in vault_files):
                        stem = os.path.splitext(os.path.basename(vault_files[0]))[0]
                        search_query = stem.replace("-", " ").strip() or "note"

                    search_res = await session.call_tool(
                        "hybrid_search",
                        {"query": search_query, "limit": 10, "alpha": 0.5},
                    )
                    assert search_res.isError is False
                    search_hits = json.loads(_first_text(search_res))
                    assert isinstance(search_hits, list)

                    target_file = next(
                        (p for p in vault_files if p.lower() == "notes/rust.md" or p.lower().endswith("/rust.md")),
                        vault_files[0] if vault_files else captured_path,
                    )
                    backlinks_res = await session.call_tool(
                        "get_backlinks",
                        {"file_path": target_file},
                    )
                    assert backlinks_res.isError is False
                    backlinks_payload = json.loads(_first_text(backlinks_res))
                    assert isinstance(backlinks_payload, list)

                    traversal_res = await session.call_tool(
                        "get_file_contents",
                        {"file_path": "../etc/passwd"},
                    )
                    assert traversal_res.isError is True
                finally:
                    if captured_path is not None:
                        cleanup_res = await session.call_tool(
                            "delete_file",
                            {"file_path": captured_path, "permanent": True},
                        )
                        assert cleanup_res.isError is False

    # Run in a dedicated worker thread because Playwright's session browser keeps an active loop on the main thread.
    with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
        pool.submit(anyio.run, _run).result()


def test_mcp_two_vault_isolation(base_url: str, mcp_token: str) -> None:
    token_b = _token_b()
    if not token_b:
        pytest.skip("E2E_MCP_TOKEN_B not set; skipping 2-vault MCP E2E isolation test.")

    slug_a = _vault_slug_a()
    slug_b = _vault_slug_b()
    token_a = _token_a(mcp_token)

    url_a = f"{base_url}/api/v/{slug_a}/mcp"
    url_b = f"{base_url}/api/v/{slug_b}/mcp"
    ts = int(time.time() * 1000)
    secret_a = f"E2EVaultASecretToken_{ts}"
    secret_b = f"E2EVaultBSecretToken_{ts}"
    ping_payload = {"jsonrpc": "2.0", "id": 1, "method": "ping", "params": {}}

    # Cross-vault token probes must return 404 (not 403)
    with httpx.Client(timeout=15.0) as client:
        cross_ab = client.post(url_b, headers={"Authorization": f"Bearer {token_a}"}, json=ping_payload)
        assert cross_ab.status_code == 404

        cross_ba = client.post(url_a, headers={"Authorization": f"Bearer {token_b}"}, json=ping_payload)
        assert cross_ba.status_code == 404

    async def _run_isolation() -> None:
        path_a: str | None = None
        path_b: str | None = None

        async with (
            streamablehttp_client(url=url_a, headers={"Authorization": f"Bearer {token_a}"}, timeout=30.0) as (
                read_a,
                write_a,
                _,
            ),
            streamablehttp_client(url=url_b, headers={"Authorization": f"Bearer {token_b}"}, timeout=30.0) as (
                read_b,
                write_b,
                _,
            ),
        ):
            async with (
                ClientSession(read_a, write_a) as sess_a,
                ClientSession(read_b, write_b) as sess_b,
            ):
                init_a = await sess_a.initialize()
                init_b = await sess_b.initialize()
                assert init_a.serverInfo.name == f"second-brain:{slug_a}"
                assert init_b.serverInfo.name == f"second-brain:{slug_b}"

                try:
                    cap_a = await sess_a.call_tool(
                        "capture_inbox_note",
                        {"title": f"Vault A Isolation {ts}", "text": secret_a, "tags": ["e2e"]},
                    )
                    assert cap_a.isError is False
                    path_a = json.loads(_first_text(cap_a))["path"]

                    cap_b = await sess_b.call_tool(
                        "capture_inbox_note",
                        {"title": f"Vault B Isolation {ts}", "text": secret_b, "tags": ["e2e"]},
                    )
                    assert cap_b.isError is False
                    path_b = json.loads(_first_text(cap_b))["path"]

                    # Vault A search must not see secret_b; Vault B search must not see secret_a
                    search_a_for_b = await sess_a.call_tool("simple_search", {"query": secret_b, "max_results": 10})
                    assert search_a_for_b.isError is False
                    assert secret_b not in _first_text(search_a_for_b)

                    search_b_for_a = await sess_b.call_tool("simple_search", {"query": secret_a, "max_results": 10})
                    assert search_b_for_a.isError is False
                    assert secret_a not in _first_text(search_b_for_a)
                finally:
                    if path_a is not None:
                        await sess_a.call_tool("delete_file", {"file_path": path_a, "permanent": True})
                    if path_b is not None:
                        await sess_b.call_tool("delete_file", {"file_path": path_b, "permanent": True})

    with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
        pool.submit(anyio.run, _run_isolation).result()
