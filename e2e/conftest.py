from __future__ import annotations

import os
import re
from dataclasses import dataclass
from typing import Iterator

import pytest
from playwright.sync_api import Browser, ConsoleMessage, Error as PlaywrightError, Page, expect, sync_playwright


@dataclass(frozen=True)
class E2EConfig:
    base_url: str
    email: str
    password: str
    mcp_token: str


class BrowserErrorCollector:
    """Collects unexpected pageerror and console error events on a Playwright page."""

    def __init__(self, page: Page) -> None:
        self.page_errors: list[str] = []
        self.console_errors: list[str] = []
        self._allowed_console_patterns: list[re.Pattern[str]] = []

        page.on("pageerror", self._on_page_error)
        page.on("console", self._on_console)

    def allow_console_pattern(self, pattern: str) -> None:
        self._allowed_console_patterns.append(re.compile(pattern))

    def _on_page_error(self, exc: Exception) -> None:
        self.page_errors.append(str(exc))

    def _on_console(self, msg: ConsoleMessage) -> None:
        if msg.type != "error":
            return
        text = msg.text
        if any(p.search(text) for p in self._allowed_console_patterns):
            return
        self.console_errors.append(text)

    def assert_clean(self) -> None:
        assert not self.page_errors, f"Unexpected page errors: {self.page_errors}"
        assert not self.console_errors, f"Unexpected console errors: {self.console_errors}"


def login_via_ui(page: Page, base_url: str, email: str, password: str) -> None:
    """Authenticate through /login and wait for the Dashboard to render."""
    page.goto(f"{base_url}/login", wait_until="domcontentloaded")
    page.get_by_label("Email").fill(email)
    page.get_by_label("Password").fill(password)
    page.get_by_role("button", name="Sign in").click()
    expect(page).to_have_url(re.compile(rf"^{re.escape(base_url)}/v/[^/]+/dashboard/?$"))
    expect(page.get_by_role("heading", name=re.compile(r"^(Personal|Vault Overview)$"))).to_be_visible()


@pytest.fixture(scope="session")
def e2e_config() -> E2EConfig:
    base_url = os.environ.get("E2E_BASE_URL", "http://127.0.0.1:8098").strip().rstrip("/")
    email = os.environ.get("E2E_EMAIL", "").strip()
    password = os.environ.get("E2E_PASSWORD", "")
    mcp_token = os.environ.get("E2E_MCP_TOKEN", "").strip()
    return E2EConfig(
        base_url=base_url or "http://127.0.0.1:8098",
        email=email,
        password=password,
        mcp_token=mcp_token,
    )


@pytest.fixture(scope="session")
def base_url(e2e_config: E2EConfig) -> str:
    return e2e_config.base_url


@pytest.fixture(scope="session")
def e2e_credentials(e2e_config: E2EConfig) -> tuple[str, str]:
    if not e2e_config.email or not e2e_config.password:
        pytest.fail(
            "E2E_EMAIL and E2E_PASSWORD environment variables must be set to run browser E2E tests.",
            pytrace=False,
        )
    return e2e_config.email, e2e_config.password


@pytest.fixture(scope="session")
def mcp_token(e2e_config: E2EConfig) -> str:
    if not e2e_config.mcp_token:
        pytest.fail(
            "E2E_MCP_TOKEN environment variable must be set to run MCP E2E tests.",
            pytrace=False,
        )
    return e2e_config.mcp_token


@pytest.fixture(scope="session")
def browser() -> Iterator[Browser]:
    with sync_playwright() as playwright:
        try:
            launched = playwright.chromium.launch(headless=True)
        except PlaywrightError:
            chrome_path = "/usr/bin/google-chrome"
            if not os.path.exists(chrome_path):
                raise
            launched = playwright.chromium.launch(headless=True, executable_path=chrome_path)
        try:
            yield launched
        finally:
            launched.close()


@pytest.fixture()
def error_collector() -> dict[str, BrowserErrorCollector]:
    return {}


@pytest.fixture()
def page(browser: Browser, error_collector: dict[str, BrowserErrorCollector]) -> Iterator[Page]:
    context = browser.new_context(viewport={"width": 1440, "height": 900})
    pw_page = context.new_page()
    pw_page.set_default_timeout(15000)
    pw_page.set_default_navigation_timeout(20000)
    collector = BrowserErrorCollector(pw_page)
    error_collector["instance"] = collector
    try:
        yield pw_page
    finally:
        context.close()
    collector.assert_clean()


@pytest.fixture()
def auth_page(page: Page, base_url: str, e2e_credentials: tuple[str, str]) -> Page:
    email, password = e2e_credentials
    login_via_ui(page, base_url, email, password)
    return page
