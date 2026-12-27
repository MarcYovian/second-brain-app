# Tasks: Cross-Agent Memory, Retrieval Quality, Reliability & Observability Upgrades

**Input**: Design documents from `specs/001-agent-memory-upgrades/`
**Prerequisites**: [plan.md](./plan.md), [spec.md](./spec.md), [research.md](./research.md), [data-model.md](./data-model.md), [contracts/mcp-tools.md](./contracts/mcp-tools.md), [contracts/integrations-ui.md](./contracts/integrations-ui.md), [quickstart.md](./quickstart.md)

**Tests**: Required by Constitution v1.1.0 Principle V (behavioral feature tests, MCP contract tests, and multi-vault isolation tests for every behavior change).

**Organization**: Tasks are grouped by user story in priority order (P1 stories ordered US2 -> US1 -> US3 so `recall_context` builds directly on upgraded `hybrid_search`, followed by P2 US4, P3 US5, and Polish) so each story is independently testable and deliverable.

## Format: `[ID] [P?] [Story] Description`

- **[P]**: Can run in parallel (different files, no dependencies on incomplete tasks)
- **[Story]**: User story label (`[US1]`, `[US2]`, `[US3]`, `[US4]`, `[US5]`) for user story phases only
- Every task includes exact repository file paths

---

## Phase 1: Setup (Shared Infrastructure)

**Purpose**: Verify baseline test suite and prepare shared MCP protocol parameter helpers needed across multiple stories.

- [X] T001 Verify baseline Rust and frontend test suite passes in Docker via `docker compose -f docker-compose.dev.yml run --rm app sh -c 'cargo test && npm run types:check'`
- [X] T002 Inspect and add optional integer (`optional_i64`) and optional nullable string (`optional_opt_str`) argument parsing helpers if missing in `src/mcp/protocol.rs`

---

## Phase 2: Foundational (Blocking Prerequisites)

**Purpose**: Core module registration scaffolding so all user stories can be implemented without merge conflicts in shared registry files.

- [X] T003 Reserve capacity for 26 tools in `all_tools()` in `src/mcp/tools/mod.rs`
- [X] T004 [P] Add `scope::audit_logs(ctx)` vault-scoped query helper for `McpAuditLog` in `src/vault/scope.rs`

**Checkpoint**: Foundation ready; user story implementation can proceed.

---

## Phase 3: User Story 2 - Precision, Freshness & Deduplication in Knowledge Search (Priority: P1)

**Goal**: Enrich indexed section breadcrumbs with note title, folder, and tags; upgrade `hybrid_search` with backward-compatible filtering, per-note deduplication, opt-in recency boost, and freshness/classification metadata on `SearchHit`.

**Independent Test**: Index notes across active, archive, and multi-project folders (with identical section headings, multiple long sections, tags, and statuses), call `hybrid_search` with default and explicit filters, and verify deduplication, archive/status exclusion, hit metadata, and enriched breadcrumbs.

### Implementation for User Story 2

- [X] T005 [P] [US2] Add `ChunkContext` (`ChunkContext.title`, `ChunkContext.folder`, `ChunkContext.tags` per `data-model.md`) and enrich chunk `breadcrumb` (`SearchHit.breadcrumb` per `data-model.md`) in `src/vault/chunker.rs`
- [X] T006 [US2] Pass `ChunkContext` (title, folder, extracted tags) from `index_single_note` into `chunk_markdown` in `src/vault/indexer.rs` (depends on T005)
- [X] T007 [US2] Add `HybridSearchOptions` (`HybridSearchOptions.folder`, `HybridSearchOptions.exclude_archive`, `HybridSearchOptions.tag`, `HybridSearchOptions.modified_within_days`, `HybridSearchOptions.exclude_statuses`, `HybridSearchOptions.dedupe_by_note`, `HybridSearchOptions.recency_boost` per `data-model.md`), extend `SearchHit` (`SearchHit.modified_at`, `SearchHit.tags`, `SearchHit.status` per `data-model.md`), and implement candidate over-fetching, filtering, per-note deduplication, and opt-in rank-based `recency_boost` in `src/vault/search.rs`
- [X] T008 [US2] Re-export `HybridSearchOptions` and `ChunkContext` in `src/vault/mod.rs` and verify web search compatibility in `src/http/handlers/search.rs` (depends on T005, T007)
- [X] T009 [US2] Expose optional `hybrid_search` filter/dedupe/recency parameters in schema and handler per `contracts/mcp-tools.md` in `src/mcp/tools/search.rs` (depends on T007, T008)

### Tests for User Story 2

- [X] T010 [P] [US2] Add unit/integration tests for enriched breadcrumbs (title, folder, tags across matching headings) in `tests/vault_indexer.rs`
- [X] T011 [P] [US2] Add search precision tests (archive/status defaults, widened candidate pool when top matches are filtered out, folder/tag/recency filters, `dedupe_by_note`, `recency_boost`, `SearchHit` metadata) in `tests/vault_search.rs`
- [X] T012 [P] [US2] Add MCP `hybrid_search` backward-compatibility and filter contract tests in `tests/mcp_tools.rs`

**Checkpoint**: User Story 2 is independently functional and verified.

---

## Phase 4: User Story 1 - Single-Round-Trip Session Onboarding & Context Recall (Priority: P1)

**Goal**: Inject a <=2,000-char `AGENTS.md` summary + `recall_context` directive into MCP `initialize.instructions`, and expose the composite read-only `recall_context` MCP tool returning `ACTIVE_STATE.md`, recent handoffs, and optional topic search hits in one call.

**Independent Test**: Call MCP `initialize` against vaults with and without `AGENTS.md` (including >2,000-char files) and call `recall_context` with and without `topic` across two vaults to verify single-round-trip retrieval and strict vault isolation.

### Implementation for User Story 1

- [X] T013 [P] [US1] Implement `build_initialize_instructions(&VaultContext)` (reading `AGENTS.md`, appending `recall_context` directive, enforcing 2,000-char line-safe truncation with fallback per `contracts/mcp-tools.md`) in `src/vault/context.rs`, re-export in `src/vault/mod.rs`, and wire it into `"initialize"` dispatch in `src/mcp/mod.rs`
- [X] T014 [P] [US1] Implement `recall_context` domain action returning `SessionContextBrief` (`SessionContextBrief.vault_slug`, `SessionContextBrief.vault_name`, `SessionContextBrief.active_state`, `SessionContextBrief.recent_handoffs`, `SessionContextBrief.topic_hits` per `data-model.md`) in `src/actions/context_recall.rs` and register module in `src/actions/mod.rs` (uses upgraded `hybrid_search` from T007)
- [X] T015 [US1] Register read-only `recall_context` MCP tool per `contracts/mcp-tools.md` in `src/mcp/tools/search.rs` (depends on T014)

### Tests for User Story 1

- [X] T016 [P] [US1] Add MCP `initialize.instructions` (normal, missing `AGENTS.md`, >2,000-char truncation) and `recall_context` (with/without topic) feature tests in `tests/mcp_tools.rs`
- [X] T017 [P] [US1] Add cross-vault isolation tests verifying `initialize.instructions` and `recall_context` never leak data across vaults in `tests/multi_vault.rs`

**Checkpoint**: User Stories 2 and 1 work end-to-end and are independently testable (Core MVP).

---

## Phase 5: User Story 3 - Structured Session Handoffs & Negative Knowledge Without Wiki Pollution (Priority: P1)

**Goal**: Guard `inbox_synthesis::run` against promoting opted-out/ephemeral/handoff/lesson notes into `02_wiki/`, and provide a single structured `save_session_note` MCP tool writing to `01_projects/<slug>/handoffs/` or `00_raw/handoffs/`.

**Independent Test**: Save a project-scoped handoff and an unscoped lesson via `save_session_note`, add opted-out and standard notes to `00_raw/inbox/`, run `inbox_synthesis::run`, and verify only standard inbox notes synthesize into `02_wiki/` while handoffs/lessons remain discoverable via `recall_context` and `hybrid_search`.

### Implementation for User Story 3

- [X] T018 [P] [US3] Add frontmatter opt-out guard (`auto_synthesize: false`, `status: ephemeral`, or `kind` in `["handoff", "lesson"]`) in `src/actions/inbox_synthesis.rs`
- [X] T019 [P] [US3] Implement `save_session_note` domain action validating `SessionNoteInput` (`SessionNoteInput.kind`, `SessionNoteInput.title`, `SessionNoteInput.problem`, `SessionNoteInput.failed_attempts`, `SessionNoteInput.resolution`, `SessionNoteInput.project_slug`, `SessionNoteInput.related_files`, `SessionNoteInput.tags`, `SessionNoteInput.status`, `SessionNoteInput.expires_at` per `data-model.md`), writing atomically to `01_projects/<slug>/handoffs/` or `00_raw/handoffs/`, and dispatching `NoteWritten` in `src/actions/session_notes.rs` and register module in `src/actions/mod.rs`
- [X] T020 [US3] Register `save_session_note` MCP tool per `contracts/mcp-tools.md` in `src/mcp/tools/capture.rs` (depends on T019)

### Tests for User Story 3

- [X] T021 [P] [US3] Add inbox synthesis opt-out tests (`auto_synthesize: false`, `status: ephemeral`, `kind: handoff | lesson` skipped while normal inbox notes synthesize) in `tests/automations.rs`
- [X] T022 [P] [US3] Add `save_session_note` MCP tests (project-scoped path, unscoped path, path-traversal slug rejection, invalid `expires_at` rejection, `recall_context` discovery) in `tests/mcp_tools.rs`

**Checkpoint**: All P1 user stories (US1, US2, US3) are complete and independently verified.

---

## Phase 6: User Story 4 - Multi-Agent Safe Editing & Self-Healing Index Consistency (Priority: P2)

**Goal**: Prevent lost updates via opt-in `include_hash` on `get_file_contents`, `content_hash` in write responses, and optional `expected_hash` concurrency guard on `put_content` and `patch_content`; schedule `vault:index` every 6 hours as a self-healing safety net.

**Independent Test**: Verify plain `get_file_contents` remains a JSON string, `include_hash: true` returns `{ path, content, content_hash }`, stale `expected_hash` rejects `put_content`/`patch_content` without touching disk, matching `expected_hash` succeeds with a new hash, and `vault:index` is scheduled with overlap protection.

### Implementation for User Story 4

- [X] T023 [P] [US4] Add optional `include_hash` (default `false`) to `get_file_contents` returning `{ path, content, content_hash }` only when `true` per `contracts/mcp-tools.md` in `src/mcp/tools/files.rs`
- [X] T024 [P] [US4] Add optional `expected_hash` conflict validation (rejecting missing file or hash mismatch before writing) and additive `content_hash` response field to `put_content` and `patch_content` per `contracts/mcp-tools.md` in `src/mcp/tools/editing.rs`
- [X] T025 [P] [US4] Schedule `vault:index` every 6 hours with `.without_overlapping()` per `contracts/integrations-ui.md` in `src/console/mod.rs`

### Tests for User Story 4

- [X] T026 [P] [US4] Add MCP tests for `get_file_contents` backward compatibility + `include_hash: true`, and `put_content`/`patch_content` `expected_hash` match, mismatch, and missing-file conflict rejection in `tests/mcp_tools.rs`
- [X] T027 [P] [US4] Add scheduled index reconciliation test verifying out-of-band disk changes are indexed while unchanged notes are skipped in `tests/vault_indexer.rs`

**Checkpoint**: Concurrent edit safety and scheduled index reconciliation are verified.

---

## Phase 7: User Story 5 - Proactive Vault Hygiene & Agent Usage Observability (Priority: P3)

**Goal**: Extend `vault_lint` with `expired_notes` and `superseded_active_notes`, expose read-only `lint_vault` to MCP, display a 30-day vault-scoped `audit_summary` on the Integrations page, and add daily scheduled `audit:prune` retention cleanup.

**Independent Test**: Create expired and active-folder superseded notes, verify `vault_lint` and MCP `lint_vault` report both without modifying disk; generate MCP calls across two vaults, verify `Integrations/Index` renders vault-scoped stats with empty-state safety; run `audit:prune` and verify only expired audit rows are deleted.

### Implementation for User Story 5

- [X] T028 [P] [US5] Extend `VaultLintReport` (`VaultLintReport.expired_notes`, `VaultLintReport.superseded_active_notes` per `data-model.md`), derive `Serialize`, handle malformed `expires_at` gracefully, and update summary/markdown rendering in `src/actions/vault_lint.rs`
- [X] T029 [US5] Register read-only `lint_vault` MCP tool per `contracts/mcp-tools.md` in `src/mcp/tools/maintenance.rs` (depends on T028)
- [X] T030 [P] [US5] Implement `McpAuditSummary` (`McpAuditSummary.window_days`, `McpAuditSummary.total_calls`, `McpAuditSummary.error_count`, `McpAuditSummary.error_rate`, `McpAuditSummary.top_tools`, `McpAuditSummary.token_activity` per `data-model.md`) aggregation and `prune_audit_logs(retention_days)` in `src/actions/audit_summary.rs` and register module in `src/actions/mod.rs`
- [X] T031 [US5] Create `audit:prune` console command (`--days`, default 30) in `src/console/audit_prune.rs` and register + schedule daily at `02:00` UTC with `.without_overlapping()` per `contracts/integrations-ui.md` in `src/console/mod.rs` (depends on T030)
- [X] T032 [US5] Pass vault-scoped `audit_summary` prop from `integrations::index` in `src/http/handlers/integrations.rs` (depends on T030)
- [X] T033 [P] [US5] Add `McpAuditSummary`, `McpToolUsageItem`, and `McpTokenActivityItem` interfaces to `IntegrationsIndexProps` per `contracts/integrations-ui.md` in `resources/js/types/index.ts`
- [X] T034 [US5] Render the MCP Agent Usage Summary panel (total calls, error rate, top tools, per-token activity, and empty state) in `resources/js/pages/Integrations/Index.tsx` (depends on T032, T033)

### Tests for User Story 5

- [X] T035 [P] [US5] Add `vault_lint` tests for `expired_notes`, malformed `expires_at`, and `superseded_active_notes` (including ignoring `04_archive/`) in `tests/automations.rs`
- [X] T036 [P] [US5] Add MCP `lint_vault` read-only contract and tool-count (26 tools) assertions in `tests/mcp_tools.rs`
- [X] T037 [P] [US5] Add `audit_summary` vault-isolation, empty-state, `Integrations/Index` prop, and `prune_audit_logs` retention tests in `tests/web_ui.rs` and `tests/multi_vault.rs`

**Checkpoint**: All 5 user stories are complete and independently tested.

---

## Phase 8: Polish & Cross-Cutting Concerns

**Purpose**: Final documentation alignment, contract hygiene, and full Docker quality gate verification.

- [X] T038 [P] Update `docs/blueprint.md` and `docs/runbook.md` to document the 26 MCP tools, episodic handoff convention, scheduled `vault:index` and `audit:prune` tasks, and post-deploy `vault:index --force` step (ensure zero em-dash/en-dash characters)
- [X] T039 Run full repository quality gate in Docker (`docker compose -f docker-compose.dev.yml run --rm app sh -c 'npm ci && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && npm run types:check && npm run check && npm run build'`) and verify all `quickstart.md` scenarios pass

---

## Dependencies & Execution Order

### Phase Dependencies

- **Setup (Phase 1)** -> **Foundational (Phase 2)** -> User Story Phases (Phase 3 through Phase 7) -> **Polish (Phase 8)**.
- **User Story Ordering**:
  - **Phase 3 (US2 - P1)**: No dependency on other stories; establishes enriched breadcrumbs and `HybridSearchOptions`.
  - **Phase 4 (US1 - P1)**: Uses upgraded `hybrid_search` from US2 for `recall_context.topic_hits`.
  - **Phase 5 (US3 - P1)**: Independent of US1/US2 implementation (interoperates cleanly with `recall_context` and `hybrid_search`).
  - **Phase 6 (US4 - P2)**: Completely independent of US1-US3.
  - **Phase 7 (US5 - P3)**: Independent of US1-US4 (reuses `scope::audit_logs` from Phase 2).

### Parallel Opportunities

- Within **US2**: T005 (`chunker.rs`) and T007 (`search.rs`) can run in parallel; T010, T011, T012 tests can run in parallel.
- Within **US1**: T013 (`initialize.instructions`) and T014 (`context_recall.rs`) can run in parallel.
- Within **US3**: T018 (`inbox_synthesis.rs`) and T019 (`session_notes.rs`) can run in parallel.
- Within **US4**: T023 (`files.rs`), T024 (`editing.rs`), and T025 (`console/mod.rs`) can all run in parallel.
- Within **US5**: T028 (`vault_lint.rs`), T030 (`audit_summary.rs`), and T033 (`resources/js/types/index.ts`) can run in parallel.

### Parallel Example: User Story 4

```bash
# All three implementation files are disjoint:
Task T023: "Add optional include_hash to get_file_contents in src/mcp/tools/files.rs"
Task T024: "Add expected_hash guard and content_hash response to put_content/patch_content in src/mcp/tools/editing.rs"
Task T025: "Schedule vault:index every 6 hours in src/console/mod.rs"
```

---

## Implementation Strategy

### Incremental Delivery (3 Clean PRs or Single Feature Branch)

1. **MVP Increment (Phase 1-4: US2 + US1):** Delivers enriched embeddings, precision `hybrid_search`, `initialize.instructions`, and `recall_context` (biggest immediate cross-agent impact).
2. **Safety & Episodic Increment (Phase 5-6: US3 + US4):** Adds structured `save_session_note`, `inbox_synthesis` opt-out guard, `expected_hash` optimistic concurrency, and scheduled `vault:index`.
3. **Hygiene & Observability Increment (Phase 7-8: US5 + Polish):** Adds extended `vault_lint`, `lint_vault` MCP tool, Integrations audit dashboard, `audit:prune`, docs, and full Docker quality gate.

## Notes

- All tasks follow strict `- [ ] T### [P?] [US#?] Description with file path` format.
- Remember to register every new Rust module in `src/actions/mod.rs` and `src/console/mod.rs` (unregistered modules are silently skipped by the compiler).
- Never introduce em-dash or en-dash characters in code, comments, or documentation.

---

## Phase 9: Convergence

- [X] T040 Add MCP JSON-RPC contract test exercising `hybrid_search` optional filter/dedupe/recency arguments (`folder`, `exclude_archive`, `tag`, `modified_within_days`, `exclude_statuses`, `dedupe_by_note`, `recency_boost`) and asserting `modified_at`/`tags`/`status` fields in the MCP response in `tests/mcp_tools.rs` per FR-003, FR-004, T012 (partial)
- [X] T041 Add end-to-end HTTP MCP cross-vault isolation test verifying `POST /api/v/{slug}/mcp` `recall_context` and `lint_vault` never leak `ACTIVE_STATE.md`, handoffs, search hits, or lint findings across vaults in `tests/multi_vault.rs` per FR-014, US1, T017 (partial)
- [X] T042 Add stale `expected_hash` conflict rejection assertion for `patch_content` (verifying disk content stays unchanged on mismatch) in `tests/mcp_tools.rs` per FR-008, US4/AC2, T026 (partial)

