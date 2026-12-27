# Data Model: Cross-Agent Memory, Retrieval Quality, Reliability & Observability Upgrades

**Feature**: `001-agent-memory-upgrades`
**Date**: 2026-12-27
**Database Migrations Required**: None (reuses existing `notes`, `note_chunks`, `mcp_audit_logs`, `api_tokens`, and `automation_runs` tables and existing `(vault_id, created_at)` index on `mcp_audit_logs`).

## 1. Domain Structs & Value Objects

### `HybridSearchOptions` (`src/vault/search.rs`)
Optional filter and ranking controls for `hybrid_search`.

| Field | Type | Default | Validation / Semantics |
|---|---|---|---|
| `folder` | `Option<String>` | `None` | Normalized relative prefix (trimmed, no leading/trailing `/`); matches exact folder or nested subfolder (`folder/...`) |
| `exclude_archive` | `bool` | `true` | Excludes notes whose `folder` is `04_archive` or starts with `04_archive/` |
| `tag` | `Option<String>` | `None` | Normalized tag (leading `#` stripped, case-insensitive); matches exact tag or nested child `tag/...` |
| `modified_within_days` | `Option<i64>` | `None` | Positive integer; keeps only notes with `modified_at >= now - N days` |
| `exclude_statuses` | `Vec<String>` | `["superseded", "archived"]` | Case-insensitive match against `note.frontmatter["status"]`; empty list disables status exclusion |
| `dedupe_by_note` | `bool` | `true` | Retains only the highest-ranked chunk per `note_id` |
| `recency_boost` | `bool` | `false` | Opt-in lightweight rank-based recency re-ranking favoring recently modified notes |

### `SearchHit` (`src/vault/search.rs`, extended)
Serialized hit returned by `hybrid_search` and `simple_search`.

| Field | Type | Notes |
|---|---|---|
| `note_id` | `i64` | Existing |
| `chunk_id` | `i64` | Existing |
| `path` | `String` | Existing |
| `title` | `String` | Existing |
| `heading` | `String` | Existing |
| `breadcrumb` | `String` | Enriched with note title, folder, and tags during chunking |
| `snippet` | `String` | Existing (max 240 chars) |
| `folder` | `String` | Existing |
| `modified_at` | `Timestamp` | **New** - last-modified timestamp from `Note` |
| `tags` | `Vec<String>` | **New** - extracted string tags from `Note.tags` |
| `status` | `Option<String>` | **New** - frontmatter `status` string if present |

### `ChunkContext` (`src/vault/chunker.rs`)
Metadata passed from `src/vault/indexer.rs` to enrich chunk breadcrumbs.

| Field | Type | Notes |
|---|---|---|
| `title` | `&str` | Note title (frontmatter `title`, H1, or filename stem) |
| `folder` | `&str` | Relative folder path (empty string for vault root) |
| `tags` | `&[String]` | Extracted tags (capped in breadcrumb prefix to keep embedding concise, e.g. first 5 tags) |

Breadcrumb format:
- Prefix: `"[<folder>] <title> (#tag1, #tag2)"` (omitting empty `[<folder>]` or empty `(#tags)` cleanly)
- Combined with section heading hierarchy: `"<prefix> > <section.breadcrumb>"` (or `"<prefix>"` if no headings or preamble).

### `SessionContextBrief` (`src/actions/context_recall.rs`)
Composite response for `recall_context`.

| Field | Type | Notes |
|---|---|---|
| `vault_slug` | `String` | Authorized vault slug |
| `vault_name` | `String` | Authorized vault display name |
| `active_state` | `Option<String>` | Contents of `ACTIVE_STATE.md` if present on disk |
| `recent_handoffs` | `Vec<SessionNoteSummary>` | Up to `recent_limit` (default 5, max 20) recent handoff/lesson/active notes ordered by `modified_at desc` |
| `topic_hits` | `Vec<SearchHit>` | Up to `search_limit` (default 5, max 20) hybrid search hits when `topic` is non-empty; empty array otherwise |

`SessionNoteSummary`:
- `path: String`
- `title: String`
- `kind: Option<String>`
- `status: Option<String>`
- `folder: String`
- `tags: Vec<String>`
- `modified_at: Timestamp`

### `SessionNoteInput` & `SessionNoteResult` (`src/actions/session_notes.rs`)
Structured episodic capture for `save_session_note`.

| Field | Type | Required | Validation / Default |
|---|---|---|---|
| `kind` | `enum { Handoff, Lesson }` | Yes | Must be `"handoff"` or `"lesson"` |
| `title` | `String` | Yes | Non-empty, trimmed |
| `problem` | `String` | Yes | Non-empty summary of the problem or task |
| `failed_attempts` | `Vec<String>` | No | Default `[]`; negative knowledge (dead ends, approaches that failed and why) |
| `resolution` | `String` | Yes | Resolution achieved or concrete next steps for the next agent |
| `project_slug` | `Option<String>` | No | Sanitized slug (`[a-z0-9-_]`, rejects `..` or `/`); routes to `01_projects/<slug>/handoffs/` if present, else `00_raw/handoffs/` |
| `related_files` | `Vec<String>` | No | Default `[]`; repository or vault file paths |
| `tags` | `Vec<String>` | No | Default `[]`; normalized tags (auto-includes `kind`) |
| `status` | `String` | No | Default `"active"`; allowed: `"active"`, `"resolved"`, `"superseded"` |
| `expires_at` | `Option<String>` | No | Optional ISO date `YYYY-MM-DD` validated via `Date::strptime` / parsing |

Generated Markdown frontmatter:
```yaml
---
title: "<title>"
kind: handoff # or lesson
status: active
auto_synthesize: false
tags:
  - handoff
project: "<project_slug>" # omitted if None
expires_at: "2027-01-10" # omitted if None
related_files:
  - src/vault/search.rs # omitted if empty
---
```

### `VaultLintReport` (`src/actions/vault_lint.rs`, extended)
Add `#[derive(Serialize)]` and two new fields:

| Field | Type | Notes |
|---|---|---|
| `missing_frontmatter` | `Vec<(String, Vec<&'static str>)>` | Existing |
| `missing_index_folders` | `Vec<(String, usize)>` | Existing |
| `broken_links` | `Vec<(String, i32, String)>` | Existing |
| `orphan_notes` | `Vec<String>` | Existing |
| `stale_projects` | `Vec<(String, String)>` | Existing |
| `expired_notes` | `Vec<(String, String)>` | **New** - `(path, expires_at)` where `expires_at < today` (UTC date) |
| `superseded_active_notes` | `Vec<String>` | **New** - `path` for notes outside `04_archive/` whose frontmatter `status == "superseded"` |

### `McpAuditSummary` (`src/actions/audit_summary.rs`)
Vault-scoped read-only aggregate over `mcp_audit_logs` for the Integrations page.

| Field | Type | Notes |
|---|---|---|
| `window_days` | `i64` | Rolling window (30 days) |
| `total_calls` | `usize` | Total tool invocations in window |
| `error_count` | `usize` | Count where `ok == false` |
| `error_rate` | `f64` | Percentage `0.0..=100.0` (`0.0` when `total_calls == 0`) |
| `top_tools` | `Vec<ToolUsageRow>` | `{ tool, total, errors }` sorted by `total desc`, top 10 |
| `token_activity` | `Vec<TokenActivityRow>` | `{ api_token_id, token_name, total, errors, last_called_at }` sorted by `last_called_at desc` |

## 2. State Transitions & Lifecycle Rules

- **Inbox Synthesis Guard (`src/actions/inbox_synthesis.rs`)**:
  - Pending inbox note with `auto_synthesize: false` OR `status: ephemeral` OR `kind: handoff | lesson` -> **Skipped** (remains untouched in `00_raw/inbox/`, never promoted to `02_wiki/`).
  - Standard pending inbox note -> **Synthesized** into `02_wiki/` as before.
- **Optimistic Concurrency (`put_content`, `patch_content`)**:
  - `expected_hash` omitted -> write proceeds as before (backward-compatible).
  - `expected_hash` provided -> file must exist on disk AND `content_hash(disk_bytes) == expected_hash` -> otherwise rejected with conflict error before any disk mutation.
- **Audit Log Retention (`audit:prune`)**:
  - `mcp_audit_logs` rows with `created_at < now - retention_days` (default 30 days) -> permanently deleted daily.
