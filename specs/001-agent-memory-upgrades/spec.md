# Feature Specification: Cross-Agent Memory, Retrieval Quality, Reliability & Observability Upgrades

**Feature Branch**: `001-agent-memory-upgrades`

**Created**: 2026-12-27

**Status**: Draft

**Input**: User description: "semua peningkatan! (1) Perkaya session initialization instructions + tambah composite context recall (1 round-trip saat ganti agent), (2) Naikkan presisi hybrid search (filter folder/exclude_archive/tag/status/modified_within_days, dedupe per note, metadata modified_at/tags/status, recency boost), (3) Alur khusus Negative Knowledge & Session Handoff tanpa mengotori wiki (frontmatter guard di inbox synthesis + structured session note capture), (4) Perkaya konteks section embedding dengan title/folder/tags, (5) Tutup 2 celah reliabilitas (jadwalkan index sync sebagai jaring pengaman + optimistic concurrency expected_hash pada edit), (6) Perluas vault lint (expired_notes, superseded_active_notes) + ekspos read-only ke agent + tampilkan ringkasan audit log di halaman Integrations."

## Clarifications

### Session 2026-12-27

- Q: Where should structured session handoffs and negative-knowledge lesson notes be stored inside a vault? -> A: Under `01_projects/<slug>/handoffs/` when a project slug is provided, and under `00_raw/handoffs/` when no project slug is provided (never inside `00_raw/inbox/` or `02_wiki/`).
- Q: Should recency boosting in hybrid search be opt-in or enabled by default? -> A: Opt-in (`recency_boost` defaults to `false`; callers pass `true` when they want fresher notes boosted).
- Q: What should be included inside the 2,000-character session initialization instructions? -> A: Stable vault rules (`AGENTS.md` summary) plus a directive to call `recall_context` for live `ACTIVE_STATE.md` and recent handoffs.
- Q: How should AI agents obtain a note's `content_hash` before making a guarded write with `expected_hash`? -> A: Expose `content_hash` in write responses (`put_content`, `patch_content`) and via an opt-in `include_hash: true` parameter on `get_file_contents` (default `false` keeps plain-text response).

## User Scenarios & Testing *(mandatory)*

### User Story 1 - Single-Round-Trip Session Onboarding & Context Recall (Priority: P1)

When an AI coding agent connects to a vault or resumes work on a topic started by a different agent, it immediately receives concise vault rules during session initialization and can retrieve the current active state, recent session handoffs, and top relevant knowledge matches for a topic in a single request instead of making multiple exploratory calls.

**Why this priority**: Eliminates cold-start friction, reduces wasted context tokens, and ensures every agent follows vault conventions automatically from the first turn.

**Independent Test**: Can be fully tested by initializing a new agent session against a vault containing vault rules and active state notes, verifying bounded instructions are returned, and invoking the single context-recall action with a topic query to confirm active state, recent handoffs, and top search matches arrive in one response.

**Acceptance Scenarios**:

1. **Given** a vault containing vault guidelines and an active state note, **When** an AI agent initializes a session, **Then** the initialization response includes a concise summary of the vault guidelines and guidance to invoke context recall for live session state, strictly capped at 2,000 characters.
2. **Given** a vault where guidelines or active state files do not exist yet, **When** an AI agent initializes a session, **Then** initialization succeeds cleanly with fallback vault identification instructions without error.
3. **Given** a vault with an active state note, recent handoff/active notes, and indexed knowledge notes, **When** an AI agent requests context recall for a specific topic, **Then** a single response returns the current active state, the most recent handoff/active notes, and the top relevant search matches for that topic (scoped strictly to the authorized vault).
4. **Given** an AI agent requests context recall without a topic query, **When** the request executes, **Then** it returns the current active state and recent handoff/active notes with an empty topic search list.

---

### User Story 2 - Precision, Freshness & Deduplication in Knowledge Search (Priority: P1)

When an AI agent or vault owner searches for prior decisions, architecture notes, or troubleshooting history, search results exclude archived and superseded notes by default, return at most one best-matching excerpt per note by default, include freshness and classification metadata on every hit, and accurately distinguish identically named sections across different projects.

**Why this priority**: High-precision, non-redundant retrieval directly prevents context bloat and stops agents from acting on outdated or superseded decisions.

**Independent Test**: Can be fully tested by indexing notes across active, archive, and project folders (including notes with identical section headings, multiple long sections, tags, and statuses), running hybrid search with default and explicit filters, and verifying deduplication, exclusion behavior, metadata fields, and semantic disambiguation.

**Acceptance Scenarios**:

1. **Given** a vault containing matching notes in both active folders and the archive folder, **When** a hybrid search is executed with default options, **Then** archived notes are excluded from results; when archive exclusion is explicitly disabled, archived notes are included.
2. **Given** a long note with multiple sections matching the same query, **When** a hybrid search is executed with default options, **Then** only the highest-ranked excerpt for that note is returned so a single document does not consume multiple result slots; when per-note deduplication is disabled, multiple excerpts from the same note may appear.
3. **Given** notes tagged with different labels, statuses (such as active, resolved, or superseded), folders, and modification dates, **When** a hybrid search is executed with any combination of folder, tag, excluded statuses, recency window (modified within N days), or recency boost, **Then** only notes satisfying all active filters are returned, and each hit includes its last-modified timestamp, tags, and status metadata.
4. **Given** two different project notes that both have a section titled "Troubleshooting" without repeating the project name in the section body, **When** the notes are indexed and searched semantically for one project's troubleshooting topic, **Then** the indexed section context incorporates the note title, folder, and tags so the matching project's section ranks ahead of the unrelated project's section.
5. **Given** an existing agent client that calls hybrid search using only the original query, limit, and weight parameters, **When** the request executes, **Then** the call succeeds with backward-compatible defaults and no breaking schema errors.

---

### User Story 3 - Structured Session Handoffs & Negative Knowledge Without Wiki Pollution (Priority: P1)

When an AI agent finishes a coding session or discovers a dead-end debugging path (negative knowledge), it can record a concise, structured handoff or lesson note without that raw or temporary note being automatically promoted into the permanent curated wiki.

**Why this priority**: Capturing failed attempts and next steps prevents the next agent from repeating the same mistakes, while protecting the curated wiki from turning into an unmaintained dump of scratchpads.

**Independent Test**: Can be fully tested by saving a structured handoff and a structured lesson note, running automated inbox synthesis, and verifying that opted-out or ephemeral notes are skipped while normal inbox notes continue to synthesize into the wiki.

**Acceptance Scenarios**:

1. **Given** an AI agent invokes the structured session-note capture action with a kind (handoff or lesson), problem statement, failed attempts (negative knowledge), resolution or next steps, and optional related files, project slug, status, and expiration date, **When** the note is saved, **Then** a concise, standardized Markdown note with complete frontmatter is created in the designated handoff/episodic location (isolated from the permanent wiki) and queued for indexing.
2. **Given** an inbox note containing explicit opt-out metadata (such as synthesis disabled, ephemeral status, or handoff/lesson kind), **When** automated inbox synthesis runs, **Then** that note is skipped and never copied into the permanent wiki, while standard inbox notes without opt-out metadata are still synthesized normally.
3. **Given** a handoff or lesson note is saved with related files and tags, **When** another agent later runs context recall or hybrid search, **Then** the structured handoff/lesson is discoverable with its status and recency metadata.

---

### User Story 4 - Multi-Agent Safe Editing & Self-Healing Index Consistency (Priority: P2)

When multiple AI agents or a human editor work on the same vault concurrently, conflicting edits are caught before silently overwriting newer content, and periodic index verification automatically reconciles any filesystem changes missed by real-time file watching.

**Why this priority**: Protects vault integrity under concurrent human and multi-agent usage and eliminates silent search/graph index drift over time.

**Independent Test**: Can be fully tested by reading a note's version fingerprint, modifying the note externally, attempting a guarded overwrite or patch with the stale fingerprint (expecting rejection), retrying with the fresh fingerprint (expecting success), and verifying that the scheduled index job reconciles out-of-band file changes while skipping unchanged files.

**Acceptance Scenarios**:

1. **Given** an AI agent reads a note's metadata or requests content with version metadata, **When** the response is returned, **Then** it includes a deterministic content hash representing the current file version while existing plain-content reads remain backward-compatible.
2. **Given** an AI agent submits a full-content overwrite or targeted section patch with an expected content hash that does not match the current file on disk, **When** the write is attempted, **Then** the system rejects the write with a clear conflict error and leaves the file on disk untouched.
3. **Given** an AI agent submits a write with a matching expected content hash (or omits the optional expected hash for backward compatibility), **When** the write is executed, **Then** the update succeeds atomically and returns the updated path and new content hash.
4. **Given** a note was added, modified, or deleted on disk while the real-time watcher was unavailable, **When** the scheduled index verification task runs, **Then** the changed or missing notes are reconciled in the search index while unchanged notes are skipped without unnecessary re-embedding.

---

### User Story 5 - Proactive Vault Hygiene & Agent Usage Observability (Priority: P3)

Vault owners and AI agents can detect expired temporary notes and superseded notes still sitting in active folders via vault hygiene inspection, and vault owners can monitor how frequently and reliably AI agents use vault tools from the Integrations overview without audit logs growing unbounded.

**Why this priority**: Closes the feedback loop on vault health and agent adoption so the owner can prune stale memory and spot misconfigured or failing agent integrations.

**Independent Test**: Can be fully tested by creating an expired note and an active-folder superseded note, running vault hygiene inspection (both via CLI/automation and the read-only agent tool), generating agent tool calls (success and error), viewing the Integrations usage summary, and running audit log pruning to confirm old records are removed.

**Acceptance Scenarios**:

1. **Given** a vault containing a note whose expiration date is in the past and an active-folder note marked with superseded status, **When** vault hygiene inspection runs, **Then** both issues are reported under dedicated expired-notes and superseded-active-notes categories alongside existing lint checks.
2. **Given** an AI agent calls the read-only vault hygiene inspection tool, **When** the request executes within its authorized vault, **Then** it receives the structured lint report for that vault without modifying any files.
3. **Given** AI agents have invoked tools across one or more access tokens in a vault, **When** the vault owner opens the Integrations page for that vault, **Then** they see a clear usage summary showing top tool invocation counts, overall error rate, and recent activity per access token (scoped strictly to the active vault, with no note contents or raw arguments exposed).
4. **Given** operational audit log records older than the retention window exist, **When** scheduled audit log pruning runs, **Then** expired records are permanently removed while recent records within the retention window remain intact.

---

### Edge Cases

- What happens when `AGENTS.md` exceeds the 2,000-character budget during session initialization? The system truncates cleanly on a safe character/line boundary and appends a brief truncation indicator directing the agent to read the full file or call `recall_context`.
- What happens when `hybrid_search` filters exclude every candidate chunk returned by the initial retrieval window (for example, when most top matches are archived or superseded)? The system fetches a widened candidate pool before filtering and deduplicating so the requested limit is still satisfied whenever eligible notes exist.
- What happens when `expected_hash` is provided for a brand-new file that does not exist yet on disk? The system rejects the write with a clear conflict error because the expected version does not exist, rather than silently creating the file.
- What happens when a note has an invalid or unparseable `expires_at` date string in frontmatter? Vault hygiene inspection ignores malformed date values gracefully (or flags them without crashing the lint run) so a single bad frontmatter field never aborts the entire inspection.
- What happens when a structured handoff/lesson is saved with a project slug containing path traversal characters (such as `..` or absolute paths)? Canonical vault path validation rejects the request before any file is written.
- What happens when a vault has zero MCP audit log entries yet? The Integrations observability panel renders a clean empty state with zero counts and no division-by-zero error in error-rate calculation.
- What happens across multiple vaults? Every new capability (initialization instructions, context recall, search filters, structured session notes, guarded writes, vault lint tool, and Integrations audit summary) MUST strictly enforce server-side multi-vault isolation so data from one vault never leaks into another.

## Requirements *(mandatory)*

### Functional Requirements

- **FR-001**: Session initialization MUST inject a concise, vault-scoped summary derived from the vault's guidelines document (when present) plus guidance to invoke context recall for live session state, strictly capped at 2,000 characters, falling back gracefully when the file is absent.
- **FR-002**: System MUST provide a composite read-only context-recall capability for AI agents that returns, in a single call: the vault's current active state content (if present), a bounded list of recent session handoffs and active notes, and optionally the top relevant search hits for a provided topic query.
- **FR-003**: Hybrid search MUST support optional, backward-compatible filtering parameters: `folder` (prefix match), `exclude_archive` (default `true`), `tag`, `modified_within_days`, `exclude_statuses` (default excluding `superseded` and `archived`), `dedupe_by_note` (default `true`), and optional `recency_boost` (opt-in, default `false`, applying light freshness weighting when `true`).
- **FR-004**: Hybrid search results MUST include note freshness and classification metadata on every hit: last-modified timestamp, tags list, and frontmatter status (when present).
- **FR-005**: Section indexing MUST enrich each indexed section's context breadcrumb with the parent note's title, folder, and tags so semantic retrieval accurately distinguishes similarly titled sections across different notes and projects.
- **FR-006**: Automated inbox synthesis MUST skip notes whose frontmatter opts out of wiki promotion (including explicit `auto_synthesize: false`, ephemeral status, or episodic kinds such as `handoff` and `lesson`).
- **FR-007**: System MUST provide a single bounded, structured capture capability for AI agents to record episodic session notes (`kind`: `handoff` or `lesson`) containing structured fields for problem, failed attempts (negative knowledge), resolution or next steps, optional related files, project slug, status, and expiration date, saved under `01_projects/<slug>/handoffs/` when a project slug is provided or `00_raw/handoffs/` when omitted (never inside `00_raw/inbox/` or `02_wiki/`) and indexed automatically.
- **FR-008**: System MUST expose a deterministic `content_hash` for notes in write responses (`put_content`, `patch_content`) and via an opt-in `include_hash: true` parameter on `get_file_contents` (default `false` preserves the existing plain-text response shape), and MUST accept an optional `expected_hash` parameter on full-overwrite and section-patch edits that rejects stale writes with a conflict error before modifying disk state.
- **FR-009**: System MUST schedule periodic full-vault index verification with overlap protection so any filesystem changes missed by real-time watching are automatically reconciled while unchanged notes are skipped.
- **FR-010**: Vault hygiene inspection MUST detect and report notes with past `expires_at` dates (`expired_notes`) and active-folder notes whose frontmatter status is `superseded` (`superseded_active_notes`).
- **FR-011**: System MUST expose a read-only vault hygiene inspection capability to AI agents scoped to the authorized vault.
- **FR-012**: The Integrations page MUST display a vault-scoped summary of AI agent tool usage derived from operational audit records, including total calls, error rate, top tools by frequency, and recent activity per access token, without ever storing or displaying note contents or raw tool arguments.
- **FR-013**: System MUST enforce bounded retention on operational MCP audit logs via scheduled pruning so records older than the configured retention period are removed automatically.
- **FR-014**: All baseline 23 MCP tool names, required arguments, and default response shapes MUST remain backward-compatible, and all new capabilities MUST enforce strict server-side multi-vault isolation.

### Key Entities *(include if feature involves data)*

- **Session Context Brief**: Composite read-only view assembled per vault containing the active state document, recent episodic/active notes, and optional topic-filtered search hits.
- **Episodic Session Note (Handoff / Lesson)**: A Markdown note stored under `01_projects/<slug>/handoffs/` (when scoped to a project) or `00_raw/handoffs/` (when unscoped), with structured frontmatter (`kind`, `status`, `auto_synthesize`, `expires_at`, `related_files`, `tags`) and standardized sections for problem, failed attempts, and resolution/next steps.
- **Enriched Search Hit**: A search result pairing a deduplicated note excerpt with note identity, folder, enriched section breadcrumb, last-modified timestamp, tags, and frontmatter status.
- **Note Version Fingerprint**: A deterministic content hash computed from a note's file bytes, used for optimistic concurrency validation on edits.
- **Extended Vault Lint Report**: A structured hygiene summary adding expired notes and superseded active notes to existing frontmatter, index, broken-link, orphan, and stale-project findings.
- **Agent Usage Summary**: Vault-scoped aggregate metrics over operational audit records (tool call counts, error rate, per-token activity) bounded by a retention window.

## Success Criteria *(mandatory)*

### Measurable Outcomes

- **SC-001**: An AI agent switching into a vault can obtain vault rules, active state, recent handoffs, and topic-relevant notes in **1 context-recall call** (down from 3 to 5 sequential read/list/search calls), with initialization instructions strictly under **2,000 characters**.
- **SC-002**: Default hybrid search returns **0 archived or superseded notes** and **0 duplicate hits from the same note**, while 100% of returned hits include freshness (`modified_at`) and classification (`tags`, `status`) metadata.
- **SC-003**: Across multi-project vaults with identical section headings, semantic search for a project-specific topic ranks the correct project's section in the top result without requiring the project name to be repeated inside the section body.
- **SC-004**: 100% of episodic handoff and lesson notes recorded via the structured capture capability remain outside the curated wiki after automated inbox synthesis runs, while 100% of standard inbox notes continue to synthesize as before.
- **SC-005**: 100% of concurrent write attempts using a stale `expected_hash` are rejected without modifying the file on disk, and 100% of out-of-band file changes are reconciled on the next scheduled index verification run.
- **SC-006**: 100% of expired notes and active-folder superseded notes are surfaced by both scheduled vault hygiene checks and the read-only agent lint capability.
- **SC-007**: Vault owners can view accurate tool frequency, error rate, and per-token activity for the selected vault on the Integrations page, and audit records older than the retention window are pruned automatically.
- **SC-008**: 100% of existing baseline 23 MCP tool contracts and multi-vault isolation tests continue to pass without breaking changes.

## Assumptions

- **Initialization budget**: 2,000 characters is the hard cap for `initialize.instructions`, prioritizing stable vault rules (`AGENTS.md`) and a concise directive to call context recall for dynamic `ACTIVE_STATE.md` state so long-lived sessions do not rely on stale initialization text.
- **Tool surface discipline**: Per Constitution Principle V, episodic capture is consolidated into **1** structured tool supporting both `handoff` and `lesson` kinds (bringing total MCP tools from 23 to 26: `recall_context`, `save_session_note`, and `lint_vault`) to prevent tool-selection degradation.
- **Backward compatibility for file reads**: Existing plain-text file content retrieval keeps its default response shape; the version fingerprint (`content_hash`) is exposed via an optional `include_hash: true` flag on `get_file_contents` as well as in write tool responses (`put_content`, `patch_content`).
- **Scheduled safety-net cadence**: Periodic full-vault index verification runs every 6 hours (with overlap protection), which is safe and low-cost because unchanged files are skipped via content-hash comparison.
- **Audit log retention**: Operational MCP audit logs default to a 30-day retention window, pruned by a scheduled daily task.
- **Re-indexing after breadcrumb enrichment**: Existing deployments will run a one-time forced re-index after release so previously stored embeddings are refreshed with the enriched breadcrumbs.
