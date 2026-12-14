# Second Brain E2E Test Suites

End-to-end verification suites covering:
- `e2e/test_browser_e2e.py`: Headless Chromium Playwright browser E2E tests across auth, dashboard, notes CRUD/wikilinks/XSS sanitization, command palette search modes, knowledge graph canvas, tasks kanban persistence, API tokens one-time flash & revoke, integrations & automations manual run, and PWA assets/logout.
- `e2e/test_mcp_e2e.py`: HTTP auth/method enforcement, official Python `mcp` SDK (`streamablehttp_client` + `ClientSession`) protocol & tool lifecycle checks against `/api/v/{slug}/mcp`, and optional 2-vault isolation verification.

## Environment Variables

| Variable | Required For | Default | Description |
| --- | --- | --- | --- |
| `E2E_BASE_URL` | All tests | `http://127.0.0.1:8098` | Base URL of the running `second-brain-app` server under test |
| `E2E_EMAIL` | `test_browser_e2e.py` | `""` | Test user email used to sign in via `/login` |
| `E2E_PASSWORD` | `test_browser_e2e.py` | `""` | Test user password used to sign in via `/login` |
| `E2E_MCP_TOKEN` | `test_mcp_e2e.py` | `""` | Bearer API token with `mcp` ability for vault A |
| `E2E_MCP_SLUG_A` | `test_mcp_e2e.py` | `personal` | Primary vault slug under test |
| `E2E_MCP_TOKEN_A` | `test_mcp_e2e.py` | `$E2E_MCP_TOKEN` | Override token for vault A |
| `E2E_MCP_SLUG_B` | `test_mcp_e2e.py` | `kantor` | Secondary vault slug for 2-vault isolation test |
| `E2E_MCP_TOKEN_B` | `test_mcp_e2e.py` | `""` | Bearer token granted only to vault B (enables 2-vault isolation check) |

Run against an isolated E2E vault and test database (do not point E2E runs at a production vault).

## Running

```bash
E2E_BASE_URL=http://127.0.0.1:8098 \
E2E_EMAIL=e2e@example.com \
E2E_PASSWORD=your-e2e-password \
E2E_MCP_TOKEN=your-mcp-token \
pytest e2e/ -v
```

To run only one suite:

```bash
pytest e2e/test_browser_e2e.py -v
pytest e2e/test_mcp_e2e.py -v
```
