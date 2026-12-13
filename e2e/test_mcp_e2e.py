from __future__ import annotations

import concurrent.futures
import json
import os
import time

import anyio
import httpx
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


def test_mcp_auth_and_method_enforcement(base_url: str, mcp_token: str) -> None:
    mcp_url = f"{base_url}/api/mcp"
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

        query_token_resp = client.post(
            mcp_url,
            params={"token": mcp_token},
            json=probe_payload,
        )
        assert query_token_resp.status_code == 401

        get_resp = client.get(
            mcp_url,
            headers={"Authorization": f"Bearer {mcp_token}"},
        )
        assert get_resp.status_code == 405


def test_mcp_sdk_streamable_http_tools_lifecycle(base_url: str, mcp_token: str) -> None:
    mcp_url = f"{base_url}/api/mcp"
    headers = {"Authorization": f"Bearer {mcp_token}"}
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
                assert init_result.serverInfo.name == "second-brain-app"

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
