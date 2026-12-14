import { Head, router } from '@inertiajs/react';
import {
    Bot,
    CheckCircle2,
    ChevronDown,
    ChevronRight,
    Clock,
    Inbox,
    Loader2,
    Play,
    Sparkles,
    Terminal,
    XCircle,
} from 'lucide-react';
import { Fragment, useMemo, useState } from 'react';

import AppLayout from '../../layouts/AppLayout';
import { useCurrentVault, vaultPath } from '../../lib/vaultRoutes';
import type { AutomationStatus, AutomationTrigger, AutomationsIndexProps } from '../../types';

function statusBadgeClass(status: AutomationStatus | null): string {
    if (status === 'succeeded') {
        return 'border-emerald-500/30 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300';
    }
    if (status === 'failed') {
        return 'border-rose-500/30 bg-rose-500/12 text-rose-700 dark:text-rose-300';
    }
    if (status === 'running') {
        return 'border-amber-500/30 bg-amber-500/12 text-amber-700 dark:text-amber-300';
    }
    return 'border-zinc-300 bg-zinc-100 text-zinc-600 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-400';
}

function triggerBadgeClass(trigger: AutomationTrigger): string {
    if (trigger === 'manual') {
        return 'border-violet-500/30 bg-violet-500/12 text-violet-700 dark:text-violet-300';
    }
    return 'border-sky-500/30 bg-sky-500/12 text-sky-700 dark:text-sky-300';
}

function StatusIcon({ status }: { status: AutomationStatus | null }) {
    if (status === 'succeeded') {
        return <CheckCircle2 className="h-3.5 w-3.5 text-emerald-500" />;
    }
    if (status === 'failed') {
        return <XCircle className="h-3.5 w-3.5 text-rose-500" />;
    }
    if (status === 'running') {
        return <Loader2 className="h-3.5 w-3.5 animate-spin text-amber-500" />;
    }
    return <Clock className="h-3.5 w-3.5 text-zinc-400" />;
}

function formatTimestamp(iso: string | null): string {
    if (!iso) {
        return 'Never';
    }
    const parsed = new Date(iso);
    if (Number.isNaN(parsed.getTime())) {
        return iso;
    }
    return parsed.toISOString().replace('T', ' ').slice(0, 19) + ' UTC';
}

function formatDuration(startedAt: string, finishedAt: string | null): string {
    if (!finishedAt) {
        return 'in progress';
    }
    const startMs = Date.parse(startedAt);
    const endMs = Date.parse(finishedAt);
    if (Number.isNaN(startMs) || Number.isNaN(endMs) || endMs < startMs) {
        return '-';
    }
    const diffMs = endMs - startMs;
    if (diffMs < 1000) {
        return `${diffMs}ms`;
    }
    const seconds = diffMs / 1000;
    if (seconds < 60) {
        return `${seconds.toFixed(1)}s`;
    }
    const mins = Math.floor(seconds / 60);
    const remSecs = Math.round(seconds % 60);
    return `${mins}m ${remSecs}s`;
}

export default function AutomationsIndex({ runs, inbox_stats, automations }: AutomationsIndexProps) {
    const currentVault = useCurrentVault();
    const [runningName, setRunningName] = useState<string | null>(null);
    const [nameFilter, setNameFilter] = useState<string>('all');
    const [statusFilter, setStatusFilter] = useState<string>('all');
    const [expandedRunIds, setExpandedRunIds] = useState<Record<number, boolean>>({});

    const runNames = useMemo(() => {
        const names = new Set<string>(automations.map((item) => item.name));
        for (const run of runs) {
            names.add(run.name);
        }
        return Array.from(names);
    }, [automations, runs]);

    const filteredRuns = useMemo(() => {
        return runs.filter((run) => {
            if (nameFilter !== 'all' && run.name !== nameFilter) {
                return false;
            }
            if (statusFilter !== 'all' && run.status !== statusFilter) {
                return false;
            }
            return true;
        });
    }, [runs, nameFilter, statusFilter]);

    function handleRunNow(name: string) {
        setRunningName(name);
        router.post(
            vaultPath('/automations', currentVault),
            { name },
            {
                preserveScroll: true,
                onFinish: () => setRunningName(null),
            },
        );
    }

    function toggleExpanded(runId: number) {
        setExpandedRunIds((prev) => ({
            ...prev,
            [runId]: !prev[runId],
        }));
    }

    return (
        <AppLayout>
            <Head title="Automations" />

            <div className="mx-auto max-w-6xl space-y-6">
                <header className="flex flex-wrap items-center justify-between gap-4">
                    <div>
                        <h1 className="flex items-center gap-2.5 text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                            <Bot className="h-6 w-6 text-violet-500 dark:text-violet-400" />
                            <span>Automations &amp; Scheduler</span>
                        </h1>
                        <p className="mt-0.5 text-sm text-zinc-500 dark:text-zinc-400">
                            Monitor scheduled jobs, trigger manual runs, and inspect inbox synthesis status.
                        </p>
                    </div>
                </header>

                <section className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                    <div className="flex flex-wrap items-center justify-between gap-4">
                        <div className="flex items-center gap-2.5">
                            <div className="flex h-9 w-9 items-center justify-center rounded-lg bg-violet-500/12 text-violet-600 dark:text-violet-300">
                                <Inbox className="h-4.5 w-4.5" />
                            </div>
                            <div>
                                <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                    Inbox Synthesis Queue
                                </h2>
                                <p className="text-xs text-zinc-500 dark:text-zinc-400">
                                    Tracking 00_raw/inbox/ notes processed into 02_wiki/
                                </p>
                            </div>
                        </div>

                        <div className="flex flex-wrap items-center gap-3">
                            <div className="rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-xs">
                                <span className="font-medium text-amber-700 dark:text-amber-300">Pending: </span>
                                <span className="font-mono font-semibold text-amber-900 dark:text-amber-100">
                                    {inbox_stats.pending}
                                </span>
                            </div>
                            <div className="rounded-lg border border-emerald-500/30 bg-emerald-500/10 px-3 py-1.5 text-xs">
                                <span className="font-medium text-emerald-700 dark:text-emerald-300">
                                    Synthesized:{' '}
                                </span>
                                <span className="font-mono font-semibold text-emerald-900 dark:text-emerald-100">
                                    {inbox_stats.synthesized}
                                </span>
                            </div>
                            <div className="rounded-lg border border-zinc-300 bg-zinc-100 px-3 py-1.5 text-xs dark:border-zinc-700 dark:bg-zinc-800">
                                <span className="font-medium text-zinc-600 dark:text-zinc-300">Skipped: </span>
                                <span className="font-mono font-semibold text-zinc-900 dark:text-zinc-100">
                                    {inbox_stats.skipped}
                                </span>
                            </div>
                        </div>
                    </div>
                </section>

                <section className="grid grid-cols-1 gap-4 md:grid-cols-2 lg:grid-cols-3">
                    {automations.map((automation) => {
                        const isBusy = runningName === automation.name;
                        const anyBusy = runningName !== null;

                        return (
                            <div
                                key={automation.name}
                                className="flex flex-col justify-between rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70"
                            >
                                <div className="space-y-3">
                                    <div className="flex items-start justify-between gap-2">
                                        <div>
                                            <h3 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                                {automation.label}
                                            </h3>
                                            <code className="font-mono text-[11px] text-violet-600 dark:text-violet-400">
                                                {automation.name}
                                            </code>
                                        </div>
                                        <span
                                            className={`inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium capitalize ${statusBadgeClass(
                                                automation.last_run_status,
                                            )}`}
                                        >
                                            <StatusIcon status={automation.last_run_status} />
                                            <span>{automation.last_run_status ?? 'never run'}</span>
                                        </span>
                                    </div>

                                    <p className="text-xs leading-relaxed text-zinc-600 dark:text-zinc-400">
                                        {automation.description}
                                    </p>

                                    <div className="flex flex-wrap gap-1.5">
                                        <span className="rounded border border-zinc-200 bg-zinc-50 px-2 py-0.5 font-mono text-[11px] text-zinc-700 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-300">
                                            {automation.schedule_utc}
                                        </span>
                                        <span className="rounded border border-violet-500/25 bg-violet-500/8 px-2 py-0.5 font-mono text-[11px] text-violet-700 dark:text-violet-300">
                                            {automation.schedule_wib}
                                        </span>
                                    </div>
                                </div>

                                <div className="mt-4 flex items-center justify-between gap-2 border-t border-zinc-100 pt-3 dark:border-zinc-800/80">
                                    <span className="truncate font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                                        {automation.last_run_at
                                            ? `Last: ${formatTimestamp(automation.last_run_at)}`
                                            : 'No runs recorded'}
                                    </span>
                                    <button
                                        type="button"
                                        disabled={anyBusy}
                                        onClick={() => handleRunNow(automation.name)}
                                        className="inline-flex shrink-0 items-center gap-1.5 rounded-lg bg-violet-600 px-3 py-1.5 text-xs font-medium text-white transition hover:bg-violet-500 disabled:opacity-50"
                                    >
                                        {isBusy ? (
                                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                                        ) : (
                                            <Play className="h-3.5 w-3.5" />
                                        )}
                                        <span>{isBusy ? 'Running...' : 'Run now'}</span>
                                    </button>
                                </div>
                            </div>
                        );
                    })}
                </section>

                <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                    <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
                        <div>
                            <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                <Sparkles className="h-4 w-4 text-violet-400" />
                                <span>Run History ({filteredRuns.length})</span>
                            </h2>
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">
                                Latest 50 recorded automation executions across schedule, manual, and harvester runs.
                            </p>
                        </div>

                        <div className="flex flex-wrap items-center gap-2">
                            <select
                                aria-label="Filter by automation"
                                value={nameFilter}
                                onChange={(event) => setNameFilter(event.target.value)}
                                className="rounded-lg border border-zinc-200 bg-zinc-50 px-2.5 py-1.5 text-xs text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            >
                                <option value="all">All automations</option>
                                {runNames.map((name) => (
                                    <option key={name} value={name}>
                                        {name}
                                    </option>
                                ))}
                            </select>

                            <select
                                aria-label="Filter by status"
                                value={statusFilter}
                                onChange={(event) => setStatusFilter(event.target.value)}
                                className="rounded-lg border border-zinc-200 bg-zinc-50 px-2.5 py-1.5 text-xs text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            >
                                <option value="all">All statuses</option>
                                <option value="succeeded">Succeeded</option>
                                <option value="failed">Failed</option>
                                <option value="running">Running</option>
                            </select>
                        </div>
                    </div>

                    {filteredRuns.length === 0 ? (
                        <p className="py-8 text-center text-sm text-zinc-500 dark:text-zinc-400">
                            No automation runs match the current filters.
                        </p>
                    ) : (
                        <div className="overflow-x-auto">
                            <table className="w-full border-collapse text-left text-xs">
                                <thead>
                                    <tr className="border-b border-zinc-200 text-[11px] font-semibold tracking-wider text-zinc-500 uppercase dark:border-zinc-800 dark:text-zinc-400">
                                        <th className="py-2 pr-3">Automation</th>
                                        <th className="py-2 pr-3">Status</th>
                                        <th className="py-2 pr-3">Trigger</th>
                                        <th className="py-2 pr-3">Started &amp; Duration</th>
                                        <th className="py-2 pr-3">Summary</th>
                                        <th className="py-2 text-right">Output</th>
                                    </tr>
                                </thead>
                                <tbody className="divide-y divide-zinc-100 dark:divide-zinc-800/80">
                                    {filteredRuns.map((run) => {
                                        const isExpanded = Boolean(expandedRunIds[run.id]);
                                        const hasOutput = run.output.trim().length > 0;

                                        return (
                                            <Fragment key={run.id}>
                                                <tr className="align-top hover:bg-zinc-50/70 dark:hover:bg-zinc-950/40">
                                                    <td className="py-2.5 pr-3 font-mono font-semibold whitespace-nowrap text-violet-600 dark:text-violet-400">
                                                        {run.name}
                                                    </td>
                                                    <td className="py-2.5 pr-3 whitespace-nowrap">
                                                        <span
                                                            className={`inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] font-medium capitalize ${statusBadgeClass(
                                                                run.status,
                                                            )}`}
                                                        >
                                                            <StatusIcon status={run.status} />
                                                            <span>{run.status}</span>
                                                        </span>
                                                    </td>
                                                    <td className="py-2.5 pr-3 whitespace-nowrap">
                                                        <span
                                                            className={`inline-flex rounded-full border px-2 py-0.5 font-mono text-[11px] font-medium ${triggerBadgeClass(
                                                                run.trigger,
                                                            )}`}
                                                        >
                                                            {run.trigger}
                                                        </span>
                                                    </td>
                                                    <td className="py-2.5 pr-3 font-mono text-[11px] whitespace-nowrap text-zinc-600 dark:text-zinc-400">
                                                        <div>{formatTimestamp(run.started_at)}</div>
                                                        <div className="text-[10px] text-zinc-400 dark:text-zinc-500">
                                                            Duration: {formatDuration(run.started_at, run.finished_at)}
                                                        </div>
                                                    </td>
                                                    <td className="max-w-md py-2.5 pr-3 text-zinc-700 dark:text-zinc-300">
                                                        {run.summary || '-'}
                                                    </td>
                                                    <td className="py-2.5 text-right whitespace-nowrap">
                                                        {hasOutput ? (
                                                            <button
                                                                type="button"
                                                                onClick={() => toggleExpanded(run.id)}
                                                                className="inline-flex items-center gap-1 rounded-md border border-zinc-200 bg-zinc-50 px-2 py-1 text-[11px] font-medium text-zinc-700 transition hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-300 dark:hover:bg-zinc-800"
                                                            >
                                                                {isExpanded ? (
                                                                    <ChevronDown className="h-3 w-3" />
                                                                ) : (
                                                                    <ChevronRight className="h-3 w-3" />
                                                                )}
                                                                <Terminal className="h-3 w-3" />
                                                                <span>{isExpanded ? 'Hide' : 'Logs'}</span>
                                                            </button>
                                                        ) : (
                                                            <span className="text-[11px] text-zinc-400">-</span>
                                                        )}
                                                    </td>
                                                </tr>
                                                {isExpanded && hasOutput && (
                                                    <tr className="bg-zinc-50/80 dark:bg-zinc-950/60">
                                                        <td colSpan={6} className="p-3">
                                                            <pre className="max-h-72 overflow-auto rounded-lg border border-zinc-200 bg-zinc-950 p-3 font-mono text-[11px] leading-relaxed whitespace-pre-wrap text-zinc-200 dark:border-zinc-800">
                                                                <code>{run.output}</code>
                                                            </pre>
                                                        </td>
                                                    </tr>
                                                )}
                                            </Fragment>
                                        );
                                    })}
                                </tbody>
                            </table>
                        </div>
                    )}
                </section>
            </div>
        </AppLayout>
    );
}
