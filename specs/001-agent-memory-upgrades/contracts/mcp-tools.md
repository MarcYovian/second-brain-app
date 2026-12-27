# Contract: MCP Protocol & Tool Schemas

**Feature**: `001-agent-memory-upgrades`
**Baseline**: 23 existing MCP tools preserved with full backward compatibility.
**New Tool Count**: 26 tools (+3 additive tools: `recall_context`, `save_session_note`, `lint_vault`).

## 1. `initialize` Response (`instructions` field)

- **Format**: String capped at **2,000 characters** (Unicode scalar count).
- **Contents**:
  1. Vault header: `"Vault: <name> (<kind>). All paths are relative to this vault."`
  2. Directive: `"Call recall_context at session start or topic switch for live ACTIVE_STATE.md, recent handoffs, and topic search."`
  3. Concise contents of `AGENTS.md` (if present in vault root), truncated cleanly on a line boundary if exceeding remaining budget, with suffix `"\n...[truncated; read AGENTS.md for full rules]"`.
- **Fallback**: If `AGENTS.md` does not exist or is empty, returns header + directive only.

## 2. New MCP Tools (+3)

### 2.1 `recall_context` (Read-Only)
- **Module**: `src/mcp/tools/search.rs` (delegates to `src/actions/context_recall.rs`)
- **Input Schema**:
  ```json
  {
    "type": "object",
    "properties": {
      "topic": { "type": "string", "description": "Optional topic or query to search relevant notes." },
      "recent_limit": { "type": "integer", "default": 5, "description": "Max recent handoff/active notes to include (1-20)." },
      "search_limit": { "type": "integer", "default": 5, "description": "Max topic search hits to include when topic is provided (1-20)." }
    },
    "required": []
  }
  ```
- **Output JSON**:
  ```json
  {
    "vault_slug": "work",
    "vault_name": "Work",
    "active_state": "...",
    "recent_handoffs": [
      { "path": "01_projects/app/handoffs/2026-12-27-fix.md", "title": "...", "kind": "handoff", "status": "active", "folder": "01_projects/app/handoffs", "tags": ["handoff"], "modified_at": "..." }
    ],
    "topic_hits": [ /* SearchHit[] */ ]
  }
  ```

### 2.2 `save_session_note` (Write)
- **Module**: `src/mcp/tools/capture.rs` (delegates to `src/actions/session_notes.rs`)
- **Input Schema**:
  ```json
  {
    "type": "object",
    "properties": {
      "kind": { "type": "string", "enum": ["handoff", "lesson"], "description": "Type of episodic session note." },
      "title": { "type": "string", "description": "Short descriptive title." },
      "problem": { "type": "string", "description": "Problem statement or task context." },
      "failed_attempts": {
        "type": "array",
        "items": { "type": "string" },
        "default": [],
        "description": "Negative knowledge: approaches tried that failed and why."
      },
      "resolution": { "type": "string", "description": "Resolution reached or concrete next steps." },
      "project_slug": { "type": "string", "description": "Optional project slug (saves under 01_projects/<slug>/handoffs/; otherwise 00_raw/handoffs/)." },
      "related_files": {
        "type": "array",
        "items": { "type": "string" },
        "default": [],
        "description": "Optional list of related repo or vault file paths."
      },
      "tags": {
        "type": "array",
        "items": { "type": "string" },
        "default": [],
        "description": "Optional tags."
      },
      "status": {
        "type": "string",
        "enum": ["active", "resolved", "superseded"],
        "default": "active",
        "description": "Lifecycle status of the session note."
      },
      "expires_at": { "type": "string", "description": "Optional expiration date in YYYY-MM-DD format." }
    },
    "required": ["kind", "title", "problem", "resolution"]
  }
  ```
- **Output JSON**:
  ```json
  {
    "path": "01_projects/app/handoffs/2026-12-27-fix.md",
    "kind": "handoff",
    "content_hash": "<sha256-hex>"
  }
  ```

### 2.3 `lint_vault` (Read-Only)
- **Module**: `src/mcp/tools/maintenance.rs` (delegates to `src/actions/vault_lint.rs::inspect`)
- **Input Schema**:
  ```json
  {
    "type": "object",
    "properties": {},
    "required": []
  }
  ```
- **Output JSON**: Serialized `VaultLintReport` including `missing_frontmatter`, `missing_index_folders`, `broken_links`, `orphan_notes`, `stale_projects`, `expired_notes`, and `superseded_active_notes`.

## 3. Backward-Compatible Upgrades to Existing Tools

### 3.1 `hybrid_search` (`src/mcp/tools/search.rs`)
- **Existing params preserved**: `query` (required), `limit` (default `10`), `alpha` (default `0.5`).
- **New optional params**:
  - `folder`: `string` (optional prefix filter)
  - `exclude_archive`: `boolean` (default `true`)
  - `tag`: `string` (optional tag filter)
  - `modified_within_days`: `integer` (optional positive day window)
  - `exclude_statuses`: `array<string>` (default `["superseded", "archived"]`)
  - `dedupe_by_note`: `boolean` (default `true`)
  - `recency_boost`: `boolean` (default `false`)
- **Response shape**: Array of `SearchHit` objects (all existing fields preserved + additive `modified_at`, `tags`, `status`).

### 3.2 `get_file_contents` (`src/mcp/tools/files.rs`)
- **Existing params preserved**: `file_path` (required).
- **New optional param**: `include_hash`: `boolean` (default `false`).
- **Response shape**:
  - When `include_hash` is `false` (or omitted): `Value::String(content)` (unchanged).
  - When `include_hash` is `true`: `{ "path": "<normalized>", "content": "<text>", "content_hash": "<sha256-hex>" }`.

### 3.3 `put_content` & `patch_content` (`src/mcp/tools/editing.rs`)
- **Existing params preserved**: All existing required/optional params unchanged.
- **New optional param**: `expected_hash`: `string` (optional SHA-256 hex digest).
- **Conflict behavior**: If `expected_hash` is provided and either the file does not exist or its current `content_hash` differs, returns `CallToolResult::error("conflict: expected_hash mismatch ...")` without modifying disk.
- **Success response**: Preserves all existing fields (`path`, `written` / `patched`, `mode`) and adds `"content_hash": "<new-sha256-hex>"`.
