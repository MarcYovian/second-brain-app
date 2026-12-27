# Contract: Integrations UI Observability & Scheduled Commands

**Feature**: `001-agent-memory-upgrades`
**Date**: 2026-12-27

## 1. Inertia Page Props: `Integrations/Index`

Handler: `src/http/handlers/integrations.rs::index`
Frontend Page: `resources/js/pages/Integrations/Index.tsx`
TypeScript Types: `resources/js/types/index.ts`

All existing props on `IntegrationsIndexProps` remain unchanged. Add one new vault-scoped prop:

```ts
export interface McpToolUsageItem {
    tool: string;
    total: number;
    errors: number;
}

export interface McpTokenActivityItem {
    api_token_id: number | null;
    token_name: string;
    total: number;
    errors: number;
    last_called_at: string;
}

export interface McpAuditSummary {
    window_days: number;
    total_calls: number;
    error_count: number;
    error_rate: number;
    top_tools: McpToolUsageItem[];
    token_activity: McpTokenActivityItem[];
}
```

Added to `IntegrationsIndexProps`:
- `audit_summary: McpAuditSummary`

Security & Privacy guarantees:
- Scoped strictly to `ctx.id()` (`vault_id`).
- Never includes note contents, file paths, or raw tool arguments.
- Handles `total_calls === 0` with `error_rate: 0.0` and an empty-state message in UI.
- Rows with `api_token_id: null` (e.g., OAuth or deleted tokens) display a safe fallback label (`"OAuth / Deleted Token"`).

## 2. Scheduled Tasks (`src/console/mod.rs`)

All schedules evaluate in UTC and use `.without_overlapping()` backed by `CACHE_STORE=database`.

| Command / Job | Cadence (UTC) | Purpose |
|---|---|---|
| `vault:index` | Every 6 hours (`cron("0 */6 * * *")` or `.every_six_hours()`) | Safety-net index reconciliation across active vaults; skips unchanged notes by `content_hash` |
| `audit:prune` | Daily at `02:00` UTC (`daily_at("02:00")`) | Deletes `mcp_audit_logs` rows older than retention window (default 30 days) |

## 3. Console Command: `audit:prune`

- **File**: `src/console/audit_prune.rs` (registered in `src/console/mod.rs`)
- **Arguments / Flags**: `--days <N>` (optional integer, default `30`, minimum `1`).
- **Behavior**: Deletes rows from `mcp_audit_logs` where `created_at < now - N days` and logs deleted count to console.
