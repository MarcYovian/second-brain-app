# Quickstart Validation Guide: Cross-Agent Memory, Retrieval Quality, Reliability & Observability Upgrades

**Feature**: `001-agent-memory-upgrades`
**Spec**: [spec.md](./spec.md) | **Contracts**: [mcp-tools.md](./contracts/mcp-tools.md), [integrations-ui.md](./contracts/integrations-ui.md)

## Prerequisites

- Docker and Docker Compose installed on host (all Rust/Node commands run inside the dev container).
- Full quality gate command:
  ```bash
  docker compose -f docker-compose.dev.yml run --rm app sh -c \
    'npm ci && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && npm run types:check && npm run check && npm run build'
  ```

## Validation Scenarios

### 1. Session Initialization & Single-Round-Trip Context Recall (US1)
1. Provision a test vault containing `AGENTS.md`, `ACTIVE_STATE.md`, and at least one handoff note under `01_projects/demo/handoffs/`.
2. Send MCP `initialize` to `/api/v/{slug}/mcp`:
   - Verify `result.instructions` contains vault rules from `AGENTS.md`, mentions `recall_context`, and has length `<= 2000` characters.
3. Call MCP `tools/call` -> `recall_context` with `{ "topic": "demo" }`:
   - Verify one response returns `active_state`, `recent_handoffs`, and `topic_hits` strictly scoped to the authorized vault.
4. Repeat with a vault missing `AGENTS.md` and `ACTIVE_STATE.md`:
   - Verify `initialize` succeeds with fallback instructions and `recall_context` returns `active_state: null`.

### 2. Hybrid Search Precision, Deduplication & Enriched Breadcrumbs (US2)
1. Index notes in `01_projects/alpha/`, `01_projects/beta/` (both containing a `## Troubleshooting` heading), `02_wiki/` (one multi-section long note, one note with `status: superseded`), and `04_archive/`.
2. Call `hybrid_search` with only `{ "query": "troubleshooting" }`:
   - Verify archived and `superseded` notes are excluded by default.
   - Verify each note appears at most once (`dedupe_by_note: true`).
   - Verify every hit includes `modified_at`, `tags`, and `status`.
   - Verify enriched chunk breadcrumbs contain note title, folder, and tags.
3. Call `hybrid_search` with explicit `exclude_archive: false`, `dedupe_by_note: false`, `folder`, `tag`, `modified_within_days`, and `recency_boost: true`:
   - Verify each filter and ranking toggle behaves as specified in [mcp-tools.md](./contracts/mcp-tools.md).

### 3. Episodic Session Notes & Inbox Synthesis Guard (US3)
1. Call MCP `save_session_note` with `kind: "handoff"` + `project_slug: "alpha"`, and again with `kind: "lesson"` (no `project_slug`):
   - Verify files are created under `01_projects/alpha/handoffs/` and `00_raw/handoffs/` with `auto_synthesize: false`.
2. Place an inbox note in `00_raw/inbox/` with `auto_synthesize: false` (and another with `kind: lesson`) alongside a standard inbox note.
3. Run `inbox:synthesize`:
   - Verify opted-out notes are skipped and never copied to `02_wiki/`, while the standard inbox note synthesizes normally.

### 4. Optimistic Concurrency & Scheduled Index Safety Net (US4)
1. Call `get_file_contents` with `{ "file_path": "..." }` (default):
   - Verify response remains a plain JSON string (backward-compatible).
2. Call `get_file_contents` with `{ "file_path": "...", "include_hash": true }`:
   - Verify response returns `{ path, content, content_hash }`.
3. Modify the file, then call `put_content` and `patch_content` with the stale `expected_hash`:
   - Verify both return a conflict error and leave disk content unchanged.
4. Retry with the current `content_hash`:
   - Verify write succeeds and returns the new `content_hash`.
5. Verify `vault:index` is registered in the application schedule (`laravel schedule:list`) every 6 hours with overlap protection.

### 5. Extended Vault Lint, `lint_vault` Tool & Integrations Observability (US5)
1. Create a note with `expires_at` in the past and an active-folder note with `status: superseded`.
2. Run `vault:lint` and call MCP `lint_vault`:
   - Verify both surface `expired_notes` and `superseded_active_notes` without modifying vault files.
3. Execute several successful and failing MCP tool calls, then load `/v/{slug}/integrations`:
   - Verify `audit_summary` displays total calls, error rate, top tools, and per-token activity strictly for `{slug}` with no note content or raw arguments.
4. Insert an aged `mcp_audit_logs` row (>30 days old) and run `laravel audit:prune --days 30`:
   - Verify only aged rows are deleted and recent rows remain intact.

## Post-Deploy Production Note

After promoting to production, run a one-time forced re-index so existing chunk embeddings pick up the enriched breadcrumbs:

```bash
docker compose exec app laravel vault:index --force
```
