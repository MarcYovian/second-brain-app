# Second Brain App Constitution

## Core Principles

### I. Vault as Single Source of Truth

Note content MUST live exclusively in Obsidian-compatible Markdown files (`.md` with YAML frontmatter and wikilinks) inside each vault directory under `VAULTS_ROOT`, with each vault maintained as its own Git repository separate from `second-brain-app`. PostgreSQL tables (`notes`, `note_chunks`, `note_links`, `note_tasks`, `inbox_items`) store derived index state and application metadata only. Derived `note*` tables MUST be written exclusively by `src/vault/indexer.rs`, and the full search, graph, and task index MUST remain rebuildable from disk at any time via `vault:index`. External vault modifications (Obsidian desktop, `git pull`) MUST be supported via `vault:watch` and scheduled re-indexing without data loss.

Rationale: Preserves portable, human-owned plain-text knowledge independent of database lifecycles.

### II. Single Domain Logic and Write Path

All application entry points (Web/Inertia UI, HTTP API, MCP tools, scheduler, queue jobs, and CLI commands) MUST delegate business and vault logic to shared functions in `src/vault/` and `src/actions/`. HTTP handlers and MCP tool definitions MUST NOT duplicate vault parsing, editing, or indexing logic. Every filesystem write to a vault MUST pass through `src/vault/` with canonical path validation rejecting traversal or symlink escapes outside `VAULTS_ROOT`, atomic temporary-file-then-rename writes, and queued re-indexing. Vault Git synchronization MUST execute via `laravel::process::Process` with direct argument arrays (no shell invocation), container UID `1000:1000` parity, and scheduled daily commits (`23:00 WIB` / `16:00 UTC`) rather than commit-per-write.

Rationale: Prevents behavioral drift across UI, MCP, and automation paths while protecting vault files under concurrent access.

### III. Strict Multi-Vault Isolation (NON-NEGOTIABLE)

Vault selection MUST be enforced server-side from URL routes (`/v/{slug}/...`, `/api/v/{slug}/...`) or dynamic host-based subdomain routing (`src/vault/host.rs` via `VAULT_HOST_SUFFIX` or `vaults.settings.host`) and MUST NEVER be accepted as an MCP tool argument. API tokens MUST authorize per vault through explicit `api_token_vaults` pivot grants with fail-closed semantics (zero grants equals zero vault access; the legacy `/api/mcp` alias MUST only succeed for tokens with exactly one vault grant). Missing, archived, invalid, or unauthorized vault slugs MUST return a uniform `404 Not Found` (not `403`) via `ResolveVault` to prevent slug enumeration. All vault-scoped database queries MUST go through an authorized `VaultContext` (`src/vault/context.rs`) and scoped helpers in `src/vault/scope.rs`, reinforced by PostgreSQL composite foreign keys (`(vault_id, id)`). MCP audit logs (`mcp_audit_logs`) MUST record execution metadata without storing note contents or raw tool arguments.

Rationale: Multiple vaults share one Rust process and one PostgreSQL database, requiring defense-in-depth at routing, authorization, application scoping, and schema layers.

### IV. Framework-First Laravel for Rust Conventions

Contributors MUST read the installed framework documentation in `docs/laravel-rust-0.3.0/` and the `.agents/skills/` guides before implementing features; APIs MUST NOT be guessed from Laravel PHP or raw Axum patterns. Built-in `laravel-rust` subsystems (guards, `Valid<T>` / `Query<T>`, policies, search, queue, scheduler, cache, throttling, and process runner) MUST be used before introducing custom infrastructure.

- Keep `[lib] name = "app"` in `Cargo.toml` and explicitly register every new module in `src/lib.rs` / `mod.rs` (unregistered modules are silently skipped by the compiler, including jobs, commands, listeners, and schedules).
- Keep handlers lean and strictly resource-oriented (`index`, `create`, `store`, `show`, `edit`, `update`, `destroy`); model non-CRUD operations as focused sub-resource handler modules.
- Keep a model's enum, policy, and factory in the same `src/models/<model>.rs` file, avoid generic `helpers`/`common`/`utils` modules, and avoid speculative repository traits or wrapper layers.
- Keep database migrations in `database/migrations/` forward-only Rust files and load relationships explicitly with `.with(...)` or `with_count` (never lazy-load).
- Build frontend pages with Inertia v3 (`<Link>`, `<Form>`), React 19, TypeScript with explicit prop interfaces matching Rust `props!`, and Tailwind v4 via `@theme` in `resources/css/app.css` (no `tailwind.config.js`), never exposing sensitive model fields.
- Write direct, idiomatic Rust with sparse why-only comments. All code, comments, and documentation MUST NOT contain em-dash or en-dash characters.

Rationale: Keeps the codebase predictable across human and AI contributors and aligned with the pinned `laravel-rust 0.3.0` framework.

### V. Focused Behavioral Testing and Quality Gates

Behavior changes MUST be verified with automated tests (`#[laravel::test]` HTTP feature tests with subsystem fakes such as `queue::fake()` and `mail::fake()`, direct tests for actions, jobs, and scheduled logic, Python `unittest` for `scripts/`, and E2E tests where applicable) rather than throwaway scripts. Tests MUST verify application behavior, public/MCP contracts, and multi-vault isolation rather than testing framework internals. MCP contract evolution MUST preserve backward compatibility for the baseline 23 MCP tool names, required arguments, and response shapes; additive tools and optional parameters with safe defaults are permitted, and the MCP tool surface MUST remain bounded and purposeful to avoid overlapping schemas that degrade LLM tool selection. Before committing, the quality gate MUST pass: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, `npm run types:check`, `npm run check`, and `npm run build` (run inside Docker via `docker compose -f docker-compose.dev.yml run --rm app ...` on hosts without local Rust or Node toolchains).

Rationale: Ensures changes stay aligned with the repository's CI checks (5 checks on PRs to main; 6 checks plus Docker Build Check on promotion to production), protects existing MCP clients from breaking changes, and keeps agent tool selection reliable.

## Operational, Security, and Hardware Constraints

- **Homelab CPU Constraint (No AVX2):** The target homelab CPU lacks AVX2 instructions. `Cargo.toml` MUST retain `fastembed` with the `ort-load-dynamic` feature, and `Dockerfile` MUST ship Microsoft ONNX Runtime `v1.32.0` configured through `ORT_DYLIB_PATH`. Local embedding generation (`ParaphraseMLMiniLML12V2`, 384 dimensions) MUST execute on blocking threads or queue workers, never directly on async HTTP request handlers.
- **Stack and Infrastructure Isolation:** Deploy as a single production image across Docker Compose services (`app`, `queue`, `scheduler`, `watcher`, `migrate`) backed by dedicated PostgreSQL 17 with `pgvector`. Containers, volumes, credentials, and `second_brain_net` MUST remain isolated from other host stacks; only `app` attaches to external `cloudflare_net`.
- **Authentication, Transport, and Secrets:** Single-user authentication uses session + CSRF for web UI, SHA-256 hashed Bearer tokens (`Authorization` header only; query-string tokens are forbidden), and co-hosted OAuth 2.1 + PKCE (`docs/adr/ADR-005-mcp-oauth.md`) for web MCP clients over stateless Streamable HTTP (`/api/v/{slug}/mcp`). Login, webhook, and public endpoints MUST enforce rate limits (`Throttle::per_minute`). `.env` files MUST NEVER be committed, and secrets or tokens MUST NEVER be printed in logs, audit records, or command output.
- **Scheduling, Timezones, and Data Retention:** `laravel-rust` schedules evaluate in UTC (`WIB = UTC+7`, no DST). Scheduled tasks MUST declare `.without_overlapping()` backed by shared cache (`CACHE_STORE=database`) and record executions in `automation_runs`. High-volume operational logs such as `mcp_audit_logs` MUST define bounded retention or scheduled pruning policies when surfaced for observability so homelab PostgreSQL storage does not grow unbounded.

## Development Workflow and Delivery Policy

- **Branch and PR Promotion Flow:** Feature, fix, and chore branches MUST be submitted via pull request to `main` and pass all 5 CI checks (`PR Branch Guard`, `Rust`, `Frontend`, `Python`, `Security`). Releases MUST promote `main` to `production` via pull request (6 CI checks including `E2E`, plus Docker Build Check), whose merge triggers the GHCR build and homelab deploy. Direct PRs to `production` from other branches are rejected by CI.
- **Documentation and Architecture Records:** Lasting architectural decisions MUST be recorded in ADRs under `docs/adr/` and kept consistent with `docs/blueprint.md` and `docs/runbook.md`. Spec Kit SDD artifacts (`/speckit-specify` -> `/speckit-plan` -> `/speckit-tasks` -> `/speckit-implement` -> `/speckit-converge`) and bug triage reports (`.specify/bugs/<slug>/`) MUST verify compliance with this constitution.
- **Local Development and Host Scripts:** Use `docker compose -f docker-compose.dev.yml up` for hot-reload development on hosts without local toolchains. Host-only scripts (`scripts/host_harvester.py`) MUST run outside the container and interact with the application exclusively over authenticated HTTP APIs.

## Governance

This constitution supersedes ad-hoc development practices for `second-brain-app` during specification, planning, implementation, and code review.

- **Amendment Procedure:** Changes to principles, constraints, or workflow rules MUST be proposed via pull request targeting `main`, update the version and `Last Amended` date below, and keep `AGENTS.md`, `docs/blueprint.md`, and `docs/adr/` synchronized when rules evolve.
- **Versioning Policy:** Versions follow Semantic Versioning (`MAJOR.MINOR.PATCH`): `MAJOR` for backward-incompatible principle removals or fundamental architectural redefinitions; `MINOR` for new principles/sections or materially expanded governance rules; `PATCH` for clarifications, wording fixes, and non-semantic refinements.
- **Compliance Review:** Pull request reviews, `/speckit-plan` Constitution Checks, and `/speckit-analyze` consistency passes MUST verify compliance with every core principle and constraint. Justified exceptions MUST be documented explicitly in the plan or PR, and lasting deviations MUST be captured in a new ADR under `docs/adr/`. Use `AGENTS.md` and `.agents/skills/` for day-to-day runtime implementation guidance.

**Version**: 1.1.0 | **Ratified**: 2026-12-25 | **Last Amended**: 2026-12-27
