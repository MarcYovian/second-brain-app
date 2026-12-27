# Phase 0 Research: Cross-Agent Memory, Retrieval Quality, Reliability & Observability Upgrades

**Feature**: `001-agent-memory-upgrades`
**Date**: 2026-12-27

## 1. MCP `initialize.instructions` Assembly & Truncation

- **Decision**: Read `AGENTS.md` from `vault_ctx.fs()` inside `src/mcp/mod.rs` during `"initialize"` dispatch via a shared helper in `src/vault/` (e.g., `build_initialize_instructions(&VaultContext)`), append a short directive instructing agents to call `recall_context` for live `ACTIVE_STATE.md` and recent handoffs, and cap total output at 2,000 Unicode characters (truncating cleanly on a line boundary when possible with a brief truncation note).
- **Rationale**: `initialize` runs once per MCP connection, so keeping it focused on stable vault rules (`AGENTS.md`) avoids stale mutable state in long-lived sessions while giving every connecting agent (Claude Code, OpenCode, Gemini) immediate vault conventions. Missing `AGENTS.md` falls back cleanly to the existing single-line vault summary without error.
- **Alternatives considered**:
  - Including `ACTIVE_STATE.md` inline in `initialize.instructions`: Rejected because long-lived MCP sessions do not re-run `initialize`, causing stale state to linger in agent instructions.
  - Exposing MCP Resources (`resources/list`, `resources/read`): Deferred to keep protocol surface minimal and universally supported across all MCP clients (some clients only invoke `tools`).

## 2. Composite `recall_context` Tool & Episodic Discovery

- **Decision**: Add a shared domain function `recall_context(ctx, options)` in `src/vault/` (or `src/actions/context_recall.rs`) exposed as the `recall_context` MCP tool. In one round-trip, it returns:
  1. `active_state`: contents of `ACTIVE_STATE.md` (if present, else `null`),
  2. `recent_handoffs`: up to `recent_limit` (default 5, max 20) recently modified notes matching handoff/lesson paths (`01_projects/*/handoffs/`, `00_raw/handoffs/`) or frontmatter `kind` in `["handoff", "lesson"]` (excluding `archived`/`superseded`),
  3. `topic_hits`: when `topic` is non-empty, the top `search_limit` (default 5, max 20) results from upgraded `hybrid_search` with `exclude_archive: true` and `dedupe_by_note: true`.
- **Rationale**: Replaces 3 to 5 exploratory cold-start tool calls (`get_file_contents`, `list_files_in_dir`, `complex_search`, `hybrid_search`) with one deterministic, vault-scoped call while reusing existing `scope::notes(ctx)` and `hybrid_search`.
- **Alternatives considered**:
  - Requiring agents to chain `batch_get_file_contents` + `hybrid_search`: Rejected because it still requires knowing handoff file paths ahead of time and wastes multiple agent turns.

## 3. Precision Filtering, Deduplication & Recency Boost in `hybrid_search`

- **Decision**: Introduce `HybridSearchOptions` in `src/vault/search.rs` with backward-compatible defaults (`folder: None`, `exclude_archive: true`, `tag: None`, `modified_within_days: None`, `exclude_statuses: vec!["superseded", "archived"]`, `dedupe_by_note: true`, `recency_boost: false`). Keep existing `hybrid_search(...)` call sites working (either via a new `hybrid_search_with_options` or updating internal callers with `HybridSearchOptions::default()`).
  - **Filtering strategy**: Because `laravel-rust 0.3.0`'s `SearchQuery<NoteChunk>` only filters columns marked `#[search(filterable)]` directly on `NoteChunk` (`vault_id`, `note_id`), we over-fetch candidate chunks (e.g., `(limit * 6).clamp(30, 300)`) with `.with(NoteChunk::note)` and apply folder prefix, archive exclusion (`04_archive`), tag matching (exact or nested `tag/...`), `modified_within_days`, frontmatter `status` exclusion, and per-note deduplication (keeping the first/highest-ranked chunk per `note_id`) in Rust. When `recency_boost` is `true`, apply a deterministic rank-based recency re-ranking over the deduplicated candidates (combining base rank score `1.0 / (rank + 1)` with a bounded exponential freshness bonus based on `modified_at` age) before slicing to `limit`.
  - **Enriched `SearchHit`**: Add `modified_at: Timestamp`, `tags: Vec<String>`, and `status: Option<String>` (extracted from `chunk.note.frontmatter["status"]`) to `SearchHit`.
- **Rationale**: Requires zero database migrations, preserves `laravel-rust 0.3.0` `SearchQuery` compatibility, avoids large `IN (...)` clauses, and keeps search latency low for typical homelab vaults (hundreds to low-thousands of notes).
- **Alternatives considered**:
  - Denormalizing `folder`, `tags`, `status`, and `modified_at` onto `note_chunks` with new migrations and `#[search(filterable)]`: Rejected as unnecessary schema complexity for homelab vault sizes; can be revisited later if vaults exceed tens of thousands of notes.

## 4. Enriched Section Breadcrumbs in `chunk_markdown`

- **Decision**: Update `chunk_markdown` (or add a companion `chunk_markdown_with_context` / pass `ChunkContext { title, folder, tags }`) in `src/vault/chunker.rs` and call it from `src/vault/indexer.rs` so every chunk's `breadcrumb` includes the note title, folder (when non-empty), and top tags alongside the section heading hierarchy (e.g., `"[01_projects/second-brain] Second Brain Architecture (#rust, #mcp) > Troubleshooting"`). Keep `NoteChunk::embedding_input()` unchanged because it already prepends `self.breadcrumb` to `self.content`.
- **Rationale**: Zero migrations, zero additional RAM on the no-AVX2 ONNX embedder, and immediately disambiguates identically named headings across projects. Existing deployments run `vault:index --force` once after release to refresh stored embeddings.
- **Alternatives considered**:
  - Embedding `title` and `tags` dynamically inside `NoteChunk::embedding_input()` by reading `self.note`: Rejected because `laravel::search::sync` operates on `NoteChunk` rows directly without guaranteed eager-loaded `note` relations.

## 5. Episodic Session Notes & Inbox Synthesis Opt-Out Guard

- **Decision**:
  - In `src/actions/inbox_synthesis.rs`, after parsing frontmatter in `run()`, skip any inbox note where `frontmatter.auto_synthesize == false`, OR `frontmatter.status` is `"ephemeral"`, OR `frontmatter.kind` is `"handoff"` or `"lesson"` (case-insensitive), incrementing `skipped` without creating a wiki note or marking it synthesized.
  - Add a shared action `save_session_note` in `src/actions/session_notes.rs` (registered in `src/actions/mod.rs`) exposed as a single MCP tool `save_session_note` in `src/mcp/tools/capture.rs`.
  - Storage path: `01_projects/<sanitized-slug>/handoffs/YYYY-MM-DD-<title-slug>.md` when `project_slug` is provided, or `00_raw/handoffs/YYYY-MM-DD-<title-slug>.md` when omitted. All paths pass through `Vault::write_atomic` (canonical traversal/symlink protection) and dispatch `NoteWritten` for queued indexing.
  - Frontmatter includes `title`, `kind` (`handoff` | `lesson`), `status` (default `active`), `auto_synthesize: false`, `tags`, optional `project`, optional `expires_at` (`YYYY-MM-DD`), and optional `related_files`. Markdown body follows a strict, concise template: `## Problem`, `## Failed Attempts (Negative Knowledge)`, `## Resolution / Next Steps`, and optional `## Related Files`.
- **Rationale**: Honors Constitution Principle V (bounded MCP tool surface: 1 consolidated tool instead of separate `save_handoff` and `record_learning` tools) and keeps episodic/raw logs permanently isolated from `02_wiki/`.
- **Alternatives considered**:
  - Two separate tools (`save_handoff` + `record_learning`): Rejected to prevent overlapping schemas and tool-selection noise across 26+ tools.

## 6. Optimistic Concurrency (`expected_hash`) & Scheduled `vault:index`

- **Decision**:
  - Reuse `crate::vault::files::content_hash` (SHA-256 hex digest already used by `indexer.rs`).
  - Keep `get_file_contents` default response as `Value::String(content)` (100% backward-compatible). Add an optional `include_hash: bool` (default `false`) parameter to `get_file_contents`; when `true`, return `{ "path": ..., "content": ..., "content_hash": ... }`.
  - Include `"content_hash"` additively in `put_content` and `patch_content` success JSON responses.
  - Accept optional `expected_hash: Option<String>` in `put_content` and `patch_content`. Before writing, read existing file content (if present), compute `content_hash(&current)`, and reject with a clear conflict tool error if the file does not exist or its hash does not match `expected_hash` (case-insensitive trimmed hex comparison).
  - Register `schedule.command("vault:index").every_six_hours().without_overlapping();` (or `.cron("0 */6 * * *")` per `docs/laravel-rust-0.3.0/scheduling.md`) in `src/console/mod.rs`.
- **Rationale**: Prevents lost updates between Obsidian desktop and concurrent agents without breaking any existing MCP client. Scheduled `vault:index` skips unchanged files by `content_hash`, making 6-hour safety-net runs fast and idempotent.
- **Alternatives considered**:
  - Changing `get_file_contents` to always return `{ content, content_hash }`: Rejected as a breaking change violating Constitution Principle V.
  - Injecting `content_hash` into `get_frontmatter`: Rejected because `get_frontmatter` returns raw YAML frontmatter JSON and injecting synthetic keys would pollute callers expecting pure frontmatter.

## 7. Extended `vault_lint`, Read-Only `lint_vault` MCP Tool & `McpAuditLog` Observability

- **Decision**:
  - Extend `VaultLintReport` in `src/actions/vault_lint.rs` with `expired_notes: Vec<(String, String)>` (`path`, `expires_at`) and `superseded_active_notes: Vec<String>` (notes outside `04_archive/` whose frontmatter `status` is `"superseded"`). Parse `expires_at` (`YYYY-MM-DD`) gracefully; ignore malformed dates without failing the lint run.
  - Expose read-only `lint_vault` MCP tool in `src/mcp/tools/maintenance.rs` calling `vault_lint::inspect(&ctx.vault)` and returning the serializable report (add `#[derive(Serialize)]` to `VaultLintReport`).
  - Add a shared query helper `mcp_audit_summary(ctx, days)` in `src/vault/scope.rs` (or `src/actions/audit_summary.rs`) reading `mcp_audit_logs` filtered by `vault_id = ctx.id()` and `created_at >= cutoff` (utilizing the existing `(vault_id, created_at)` index from migration `2026_12_14_020000_create_vaults_and_grants.rs` — zero new migrations needed). Aggregate in Rust: `total_calls`, `error_count`, `error_rate`, `top_tools` (sorted by count desc), and `token_activity` (joined with `ApiToken` names via `.with(McpAuditLog::api_token)` or a single `ApiToken` lookup for referenced IDs). Pass as `audit_summary` prop from `src/http/handlers/integrations.rs` to `resources/js/pages/Integrations/Index.tsx` (updating `resources/js/types/index.ts`).
  - Add a console command `audit:prune` (default 30 days) registered in `src/console/mod.rs` and scheduled daily (`daily_at("02:00")` UTC with `.without_overlapping()`) to delete `mcp_audit_logs` older than 30 days, satisfying Constitution v1.1.0 retention governance.
- **Rationale**: Zero new DB migrations, strict vault isolation via `vault_id`, no note content or raw arguments ever stored or rendered, and bounded PostgreSQL table size on the homelab.
- **Alternatives considered**:
  - Raw SQL `GROUP BY` queries for audit stats: Avoided in favor of typed `laravel-rust` model queries over the 30-day indexed window for simplicity and compile-time safety (homelab single-user audit volume over 30 days is small, typically hundreds to low thousands of rows).
