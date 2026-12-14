from __future__ import annotations

import re
import time
from typing import Any

from playwright.sync_api import Page, expect

LOCKED_MCP_TOOLS = (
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
)


def _pick_seeded_wikilink_target(page: Page, base_url: str) -> str:
    page.goto(f"{base_url}/notes", wait_until="domcontentloaded")
    note_cards = page.locator("main div.grid a[href*='/notes/']")
    expect(note_cards.first).to_be_visible()

    count = note_cards.count()
    fallback_path = ""
    for idx in range(count):
        card = note_cards.nth(idx)
        path_el = card.locator("div.font-mono span.truncate").first
        note_path = path_el.inner_text().strip()
        if not fallback_path and note_path:
            fallback_path = note_path
        lower = note_path.lower()
        if lower == "notes/rust.md" or lower.endswith("/rust.md"):
            return note_path[:-3] if lower.endswith(".md") else note_path

    assert fallback_path, "Expected at least one seeded note in /notes"
    return fallback_path[:-3] if fallback_path.lower().endswith(".md") else fallback_path


def _pick_seeded_search_query(page: Page) -> str:
    recent_links = page.locator("section").filter(
        has=page.get_by_role("heading", name="Recent Notes", exact=True)
    ).locator("a[href*='/notes/']")
    count = recent_links.count()
    titles: list[str] = []
    for idx in range(count):
        title = recent_links.nth(idx).locator("div.font-medium").first.inner_text().strip()
        if title:
            titles.append(title)

    for preferred in ("Ownership", "Rust"):
        if any(preferred.lower() in t.lower() for t in titles):
            return preferred

    for title in titles:
        words = [w for w in re.findall(r"[A-Za-z0-9]+", title) if len(w) >= 4]
        if words:
            return words[0]

    return "Rust"


def test_guest_redirect_wrong_login_and_authenticated_dashboard(
    page: Page,
    base_url: str,
    e2e_credentials: tuple[str, str],
    error_collector: dict[str, Any],
) -> None:
    email, password = e2e_credentials
    error_collector["instance"].allow_console_pattern(r"status of 422")

    page.goto(f"{base_url}/", wait_until="domcontentloaded")
    expect(page).to_have_url(re.compile(rf"^{re.escape(base_url)}/login$"))
    expect(page.get_by_role("heading", name="Second Brain")).to_be_visible()

    page.get_by_label("Email").fill(email)
    page.get_by_label("Password").fill("wrong-password-e2e-check")
    page.get_by_role("button", name="Sign in").click()

    error_msg = page.locator("p.text-rose-500").first
    expect(error_msg).to_be_visible()
    assert error_msg.inner_text().strip() != ""
    expect(page).to_have_url(re.compile(rf"^{re.escape(base_url)}/login$"))

    page.get_by_label("Email").fill(email)
    page.get_by_label("Password").fill(password)
    page.get_by_role("button", name="Sign in").click()

    expect(page).to_have_url(re.compile(rf"^{re.escape(base_url)}/v/[^/]+/dashboard/?$"))
    expect(page.get_by_role("heading", name=re.compile(r"^(Personal|Vault Overview)$"))).to_be_visible()
    for label in ("Total Notes", "Wiki Links", "Tasks", "Inbox Captures", "Folders", "API Tokens"):
        expect(page.locator("main").get_by_text(label, exact=True).first).to_be_visible()
    expect(page.get_by_text(re.compile(r"\d+\s+indexed semantic chunks"))).to_be_visible()

    initial_dark = bool(page.evaluate("() => document.documentElement.classList.contains('dark')"))
    page.locator("aside").get_by_role("button", name="Toggle theme").click()
    expected_dark = not initial_dark
    page.wait_for_function(
        f"() => document.documentElement.classList.contains('dark') === {str(expected_dark).lower()}"
    )

    page.reload(wait_until="domcontentloaded")
    expect(page.get_by_role("heading", name=re.compile(r"^(Personal|Vault Overview)$"))).to_be_visible()
    assert bool(page.evaluate("() => document.documentElement.classList.contains('dark')")) is expected_dark


def test_notes_crud_wikilinks_and_xss_sanitization(
    auth_page: Page,
    base_url: str,
    error_collector: dict[str, Any],
) -> None:
    # The sanitized <img> without onerror still triggers a 404 fetch for invalid-local-x in Chromium.
    error_collector["instance"].allow_console_pattern(r"status of 404")

    target_wiki_path = _pick_seeded_wikilink_target(auth_page, base_url)
    ts = int(time.time() * 1000)
    note_path = f"02_wiki/e2e-xss-check-{ts}.md"

    auth_page.goto(f"{base_url}/notes/create", wait_until="domcontentloaded")
    auth_page.locator("#note-path").fill(note_path)
    markdown_body = (
        "---\n"
        "tags: [e2e, security]\n"
        "---\n"
        f"# E2E Security Check {ts}\n\n"
        "<script>window.__xss_fired = 1;</script>\n"
        '<img src="invalid-local-x" onerror="window.__xss_img = 1">\n'
        "[bad link](javascript:alert(1))\n\n"
        f"See [[{target_wiki_path}|Linked Seed Note]] and #e2e.\n"
    )
    auth_page.locator("textarea").fill(markdown_body)
    auth_page.get_by_role("button", name="Create Note").click()

    expect(auth_page).to_have_url(re.compile(rf"^{re.escape(base_url)}/v/[^/]+/notes/\d+$"))
    created_url = auth_page.url
    markdown_container = auth_page.locator(".sb-markdown")
    expect(markdown_container).to_be_visible()

    assert auth_page.evaluate("() => [window.__xss_fired, window.__xss_img]") == [None, None]
    assert auth_page.locator(".sb-markdown script").count() == 0
    assert auth_page.locator(".sb-markdown [onerror]").count() == 0
    assert auth_page.locator('.sb-markdown a[href^="javascript:"]').count() == 0

    wikilink = auth_page.locator(".sb-markdown a.sb-wikilink").first
    expect(wikilink).to_be_visible()
    target_id = wikilink.get_attribute("data-inertia-note-id")
    assert target_id is not None and target_id.isdigit()
    wikilink.click()
    expect(auth_page).to_have_url(re.compile(rf"^{re.escape(base_url)}/v/[^/]+/notes/{target_id}$"))

    auth_page.goto(created_url, wait_until="domcontentloaded")
    auth_page.get_by_role("link", name="Edit").click()
    expect(auth_page).to_have_url(re.compile(rf"^{re.escape(created_url)}/edit$"))

    edited_marker = f"Edited persistence check {ts}"
    editor = auth_page.locator("textarea")
    editor.fill(editor.input_value() + f"\n\n{edited_marker}\n")
    auth_page.get_by_role("button", name="Save Changes").click()

    expect(auth_page).to_have_url(created_url)
    expect(auth_page.locator(".sb-markdown")).to_contain_text(edited_marker)
    auth_page.reload(wait_until="domcontentloaded")
    expect(auth_page.locator(".sb-markdown")).to_contain_text(edited_marker)

    auth_page.get_by_role("button", name="Delete").click()
    auth_page.get_by_role("button", name="Confirm Delete").click()
    expect(auth_page).to_have_url(re.compile(rf"^{re.escape(base_url)}/v/[^/]+/notes$"))

    auth_page.reload(wait_until="domcontentloaded")
    expect(auth_page.get_by_text(note_path)).to_have_count(0)


def test_command_palette_hybrid_text_semantic_search(auth_page: Page, base_url: str) -> None:
    query_term = _pick_seeded_search_query(auth_page)

    auth_page.keyboard.press("Control+k")
    dialog = auth_page.get_by_role("dialog", name="Command Palette")
    expect(dialog).to_be_visible()

    search_input = dialog.get_by_placeholder("Search vault notes, headings, concepts, or jump to a page...")
    search_input.fill(query_term)

    first_result = dialog.locator("ul li button").first
    expect(first_result).to_be_visible()

    dialog.get_by_role("button", name="Text", exact=True).click()
    expect(dialog.get_by_text("Searching vault (text)...")).to_have_count(0)
    expect(first_result).to_be_visible()

    dialog.get_by_role("button", name="Semantic", exact=True).click()
    expect(dialog.get_by_text("Searching vault (semantic)...")).to_have_count(0)
    expect(first_result).to_be_visible()

    dialog.get_by_role("button", name="Hybrid", exact=True).click()
    expect(dialog.get_by_text("Searching vault (hybrid)...")).to_have_count(0)
    expect(first_result).to_be_visible()

    search_input.press("Enter")
    expect(auth_page).to_have_url(re.compile(rf"^{re.escape(base_url)}/v/[^/]+/notes/\d+$"))


def test_knowledge_graph_canvas_renders(auth_page: Page, base_url: str) -> None:
    auth_page.goto(f"{base_url}/graph", wait_until="domcontentloaded")
    expect(auth_page.get_by_role("heading", name="Knowledge Graph")).to_be_visible()

    canvas = auth_page.locator("canvas")
    expect(canvas).to_be_visible()
    box = canvas.bounding_box()
    assert box is not None and box["width"] > 200 and box["height"] > 200

    folder_select = auth_page.get_by_label("Filter graph by folder")
    options = folder_select.locator("option")
    if options.count() > 1:
        second_val = options.nth(1).get_attribute("value") or ""
        if second_val:
            folder_select.select_option(second_val)
            folder_select.select_option("")

    highlight_input = auth_page.get_by_placeholder("Highlight nodes by title or path...")
    highlight_input.fill("rust")
    highlight_input.fill("")


def test_tasks_kanban_move_and_persist(auth_page: Page, base_url: str) -> None:
    auth_page.goto(f"{base_url}/tasks", wait_until="domcontentloaded")
    expect(auth_page.get_by_role("heading", name="Task Board")).to_be_visible()

    todo_col = auth_page.locator("section").filter(has=auth_page.get_by_role("heading", name="Todo", exact=True))
    in_progress_col = auth_page.locator("section").filter(
        has=auth_page.get_by_role("heading", name="In Progress", exact=True)
    )

    first_todo_card = todo_col.locator("article").first
    expect(first_todo_card).to_be_visible()
    task_text = first_todo_card.locator("p").first.inner_text().strip()
    assert task_text

    first_todo_card.get_by_role("button", name="Move task forward to in_progress").click()
    moved_card = in_progress_col.locator("article").filter(has_text=task_text).first
    expect(moved_card).to_be_visible()

    auth_page.reload(wait_until="domcontentloaded")
    persisted_card = in_progress_col.locator("article").filter(has_text=task_text).first
    expect(persisted_card).to_be_visible()

    persisted_card.get_by_role("button", name="Move task back to todo").click()
    expect(todo_col.locator("article").filter(has_text=task_text).first).to_be_visible()


def test_api_tokens_one_time_flash_and_revoke(auth_page: Page, base_url: str) -> None:
    ts = int(time.time() * 1000)
    token_name = f"e2e-browser-token-{ts}"

    auth_page.goto(f"{base_url}/api-tokens", wait_until="domcontentloaded")
    expect(auth_page.get_by_role("heading", name="API Tokens")).to_be_visible()

    auth_page.get_by_label("Token Name").fill(token_name)
    mcp_cb = auth_page.get_by_label("mcp")
    if mcp_cb.is_checked():
        mcp_cb.uncheck()
    capture_cb = auth_page.get_by_label("capture")
    if not capture_cb.is_checked():
        capture_cb.check()

    vault_cb = auth_page.locator("label", has_text="(personal)").locator("input[type='checkbox']")
    if not vault_cb.is_checked():
        vault_cb.check()

    auth_page.get_by_role("button", name="Generate Token").click()

    alert = auth_page.get_by_role("alert")
    expect(alert).to_be_visible()
    plain_token = alert.locator("code").inner_text().strip()
    assert len(plain_token) > 0, "One-time token banner must render a non-empty token code block"

    auth_page.reload(wait_until="domcontentloaded")
    expect(auth_page.get_by_role("alert")).to_have_count(0)

    active_section = auth_page.locator("section").filter(
        has=auth_page.get_by_role("heading", name=re.compile(r"^Active Tokens"))
    )
    token_row = active_section.locator("div.py-3").filter(has_text=token_name).first
    expect(token_row).to_be_visible()

    token_row.get_by_role("button", name="Revoke").click()
    expect(active_section.get_by_text(token_name)).to_have_count(0)

    auth_page.reload(wait_until="domcontentloaded")
    expect(active_section.get_by_text(token_name)).to_have_count(0)


def test_integrations_23_tools_and_automations_manual_run(auth_page: Page, base_url: str) -> None:
    auth_page.goto(f"{base_url}/integrations", wait_until="domcontentloaded")
    expect(auth_page.get_by_role("heading", name="Available MCP Tools (23)")).to_be_visible()

    for tool_name in LOCKED_MCP_TOOLS:
        expect(auth_page.locator("code", has_text=tool_name).first).to_be_visible()

    filter_input = auth_page.get_by_placeholder("Filter tools...")
    filter_input.fill("hybrid_search")
    expect(auth_page.locator("code", has_text="hybrid_search").first).to_be_visible()
    expect(auth_page.locator("code", has_text="capture_inbox_note")).to_have_count(0)
    filter_input.fill("")
    expect(auth_page.locator("code", has_text="capture_inbox_note").first).to_be_visible()

    auth_page.goto(f"{base_url}/automations", wait_until="domcontentloaded")
    expect(auth_page.get_by_role("heading", name=re.compile(r"Automations"))).to_be_visible()

    lint_card = (
        auth_page.locator("div.rounded-xl")
        .filter(has=auth_page.locator("code", has_text="vault:lint"))
        .filter(has=auth_page.get_by_role("button", name="Run now"))
        .first
    )
    run_btn = lint_card.get_by_role("button", name="Run now")
    run_btn.click()

    expect(run_btn).to_be_enabled(timeout=30000)
    manual_row = auth_page.locator("table tbody tr").filter(has_text="vault:lint").filter(has_text="manual").first
    expect(manual_row).to_be_visible(timeout=30000)

    auth_page.reload(wait_until="domcontentloaded")
    expect(
        auth_page.locator("table tbody tr").filter(has_text="vault:lint").filter(has_text="manual").first
    ).to_be_visible()


def test_pwa_assets_manifest_and_logout(auth_page: Page, base_url: str) -> None:
    manifest_link = auth_page.locator('head link[rel="manifest"]')
    expect(manifest_link).to_have_attribute("href", "/manifest.webmanifest")

    manifest_resp = auth_page.request.get(f"{base_url}/manifest.webmanifest")
    assert manifest_resp.status == 200
    manifest_json = manifest_resp.json()
    assert isinstance(manifest_json.get("icons"), list) and len(manifest_json["icons"]) >= 2

    for asset_path in ("/sw.js", "/icons/icon-192.png", "/icons/icon-512.png"):
        resp = auth_page.request.get(f"{base_url}{asset_path}")
        assert resp.status == 200, f"Expected 200 for {asset_path}, got {resp.status}"

    auth_page.locator("aside").get_by_role("button", name="Sign out").click()
    expect(auth_page).to_have_url(re.compile(rf"^{re.escape(base_url)}/login$"))

    auth_page.goto(f"{base_url}/", wait_until="domcontentloaded")
    expect(auth_page).to_have_url(re.compile(rf"^{re.escape(base_url)}/login$"))
