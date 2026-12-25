# Second Brain (`second-brain-app`)

Self-hosted, local-first Markdown knowledge base and Obsidian-compatible Second Brain rebuilt as a unified full-stack application on **Laravel for Rust** + **Inertia v3 / React 19** + **PostgreSQL (pgvector)** + **FastEmbed ONNX**, with an integrated **MCP Streamable HTTP** server and **OAuth 2.1 + PKCE** authorization layer.

Plain `.md` files with YAML frontmatter inside the mounted Git vault remain the single source of truth; PostgreSQL serves as a rebuildable index for full-text/semantic search, wikilink graph edges, and Kanban tasks.

## Key Features

- **Markdown Vault & File Watcher:** Atomic file operations with path-traversal/symlink guards, automated indexing (`notify` watcher + incremental/forced CLI `vault:index`), and nightly Git sync (`23:00 WIB`).
- **Obsidian-Inspired Web UI (Inertia v3 + React 19 + Tailwind v4 + PWA):** Dashboard, Vault Explorer, Live Preview / Markdown viewer & editor with DOMPurify XSS sanitization, interactive Knowledge Graph canvas, Kanban Task board, Global Command Palette (`Ctrl+K` / `Cmd+K`), Integrations & OAuth management, API Tokens, and Automations monitor.
- **Hybrid Search:** PostgreSQL full-text search + semantic vector embeddings (`FastEmbed` ONNX Runtime) via `vault:search` and `/search`.
- **MCP Streamable HTTP Server (`POST /api/mcp`):** Exposes 23 vault, search, task, graph, periodic-note, and automation tools over JSON-RPC 2.0.
  - Supports **OAuth 2.1 + PKCE (`S256`)** (RFC 9728, RFC 8414, RFC 8707, optional RFC 7591 DCR) for web connectors such as **Gemini Web**, **Claude Web**, and **ChatGPT Custom MCP**.
  - Preserves **Static Bearer Tokens** (`/api-tokens`) with scoped abilities (`mcp`, `capture`, `harvest`) for CLI/IDE clients and automation scripts.
- **Capture & Automations:** REST Capture / Web-Clip / Daily Harvester APIs (`scripts/host_harvester.py`), Telegram Bot webhook & daily morning reminder (`08:00 WIB`), hourly inbox synthesis (`SynthesizeInbox` queued job), weekly review (`GenerateWeeklyReview` queued job), and daily vault lint.

## Tech Stack

- **Backend:** Rust (`laravel-rust 0.3`), PostgreSQL 17 + `pgvector`, `fastembed` (`ort-load-dynamic` + Microsoft ONNX Runtime `v1.32.0`)
- **Frontend:** Inertia.js v3, React 19, TypeScript, Tailwind CSS v4, Vite Plus (`vp`)
- **Containers:** 5 Docker services (`app`, `postgres`, `queue`, `scheduler`, `watcher`)

## Quickstart (Development Docker)

The host environment uses Docker for all Rust/Node toolchains:

```bash
cp .env.example .env
# Edit APP_KEY (or generate via container) and vault path

# Start PostgreSQL + app dev stack
docker compose -f docker-compose.dev.yml up

# Run full verification gate (Rust + Frontend)
docker compose -f docker-compose.dev.yml run --rm app sh -c \
  "cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test && npm run types:check && npm run check && npm run build"

# Run host harvester unit tests
python3 -m unittest -v scripts/test_host_harvester.py
```

For production deployment, SSH deploy key setup, Telegram webhooks, host harvester cron, and Gemini Web OAuth connection steps, see [docs/runbook.md](docs/runbook.md).

## CI/CD Flow

- Protected branches: `main` (default/dev) and `production` (PR required).
- Feature work targets `main` (validated by 5 CI jobs: `Rust`, `Frontend`, `Python`, `Security`, `E2E`).
- Production releases are promoted via PR from `main` to `production` (guarded by `PR Branch Guard` + `Docker Build Check`), automatically building and pushing `linux/amd64` images to GHCR and deploying to the homelab over Tailscale + SSH.

## Documentation Index

- [docs/blueprint.md](docs/blueprint.md): Full system architecture blueprint and migration plan.
- [docs/runbook.md](docs/runbook.md): Production operations, `.env`, vault deploy key, Telegram, harvester cron, backup/rollback, CI/CD, and Gemini Web OAuth setup.
- [docs/adr/](docs/adr): Architecture Decision Records (`ADR-001` Stack, `ADR-002` Hybrid Search, `ADR-003` MCP HTTP, `ADR-004` Vault Git, `ADR-005` MCP OAuth 2.1).
- [e2e/README.md](e2e/README.md): Playwright browser E2E and Python MCP SDK E2E instructions.
- [AGENTS.md](AGENTS.md): Repository conventions and dev Docker verification rules.
