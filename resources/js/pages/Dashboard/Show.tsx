import { Head, Link } from '@inertiajs/react';
import {
    AlertTriangle,
    Calendar,
    CheckSquare,
    FilePlus2,
    FileText,
    Folder,
    Inbox,
    KeyRound,
    Layers,
    Network,
} from 'lucide-react';

import AppLayout from '../../layouts/AppLayout';
import { useCurrentVault, vaultPath } from '../../lib/vaultRoutes';
import type { DashboardShowProps, TaskPriority } from '../../types';

function formatShortDate(iso: string): string {
    const parsed = new Date(iso);
    if (Number.isNaN(parsed.getTime())) {
        return iso;
    }
    return parsed.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

function priorityBadge(priority: TaskPriority): string {
    switch (priority) {
        case 'high':
            return 'bg-rose-500/15 text-rose-600 dark:text-rose-300';
        case 'medium':
            return 'bg-amber-500/15 text-amber-700 dark:text-amber-300';
        case 'low':
            return 'bg-zinc-500/15 text-zinc-600 dark:text-zinc-300';
    }
}

export default function DashboardShow({ stats, recent_notes, upcoming_tasks, folders }: DashboardShowProps) {
    const currentVault = useCurrentVault();
    const openTasks = stats.tasks_todo + stats.tasks_in_progress;

    return (
        <AppLayout>
            <Head title={currentVault ? `${currentVault.name} - Dashboard` : 'Dashboard'} />

            <div className="mx-auto max-w-6xl space-y-6">
                <header className="flex flex-wrap items-center justify-between gap-4">
                    <div>
                        <div className="flex flex-wrap items-center gap-2.5">
                            <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                                {currentVault ? currentVault.name : 'Vault Overview'}
                            </h1>
                            {currentVault && (
                                <span className="rounded-md bg-violet-500/12 px-2 py-0.5 font-mono text-xs font-medium text-violet-700 dark:text-violet-300">
                                    {currentVault.kind}
                                </span>
                            )}
                        </div>
                        <p className="mt-1 text-sm text-zinc-500 dark:text-zinc-400">
                            Knowledge index health, recent notes, and active tasks across your Markdown vault.
                        </p>
                    </div>
                    <div className="flex flex-wrap items-center gap-2">
                        <Link
                            href={vaultPath('/notes/create', currentVault)}
                            className="inline-flex items-center gap-2 rounded-lg bg-violet-600 px-3.5 py-2 text-sm font-medium text-white transition hover:bg-violet-500"
                        >
                            <FilePlus2 className="h-4 w-4" />
                            <span>New Note</span>
                        </Link>
                        <Link
                            href={vaultPath('/graph', currentVault)}
                            className="inline-flex items-center gap-2 rounded-lg border border-zinc-200 bg-white px-3.5 py-2 text-sm font-medium text-zinc-700 transition hover:bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
                        >
                            <Network className="h-4 w-4 text-sky-400" />
                            <span>Explore Graph</span>
                        </Link>
                    </div>
                </header>

                <section className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-3">
                    <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="flex items-center justify-between text-xs font-medium text-zinc-500 dark:text-zinc-400">
                            <span>Total Notes</span>
                            <FileText className="h-4 w-4 text-violet-400" />
                        </div>
                        <div className="mt-2 text-2xl font-semibold">{stats.total_notes}</div>
                        <div className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                            {stats.total_chunks} indexed semantic chunks
                        </div>
                    </div>

                    <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="flex items-center justify-between text-xs font-medium text-zinc-500 dark:text-zinc-400">
                            <span>Wiki Links</span>
                            <Network className="h-4 w-4 text-sky-400" />
                        </div>
                        <div className="mt-2 text-2xl font-semibold">{stats.total_links}</div>
                        <div className="mt-1 flex items-center gap-1.5 text-xs">
                            {stats.broken_links > 0 ? (
                                <span className="inline-flex items-center gap-1 text-amber-600 dark:text-amber-400">
                                    <AlertTriangle className="h-3.5 w-3.5" />
                                    <span>{stats.broken_links} unresolved</span>
                                </span>
                            ) : (
                                <span className="text-emerald-600 dark:text-emerald-400">All links resolved</span>
                            )}
                        </div>
                    </div>

                    <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="flex items-center justify-between text-xs font-medium text-zinc-500 dark:text-zinc-400">
                            <span>Tasks</span>
                            <CheckSquare className="h-4 w-4 text-emerald-400" />
                        </div>
                        <div className="mt-2 text-2xl font-semibold">{openTasks} open</div>
                        <div className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                            {stats.tasks_in_progress} in progress, {stats.tasks_done} done
                        </div>
                    </div>

                    <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="flex items-center justify-between text-xs font-medium text-zinc-500 dark:text-zinc-400">
                            <span>Inbox Captures</span>
                            <Inbox className="h-4 w-4 text-amber-400" />
                        </div>
                        <div className="mt-2 text-2xl font-semibold">{stats.inbox_count}</div>
                        <div className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                            <Link
                                href={vaultPath('/notes?folder=00_raw%2Finbox', currentVault)}
                                className="text-violet-600 hover:underline dark:text-violet-400"
                            >
                                Review 00_raw/inbox
                            </Link>
                        </div>
                    </div>

                    <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="flex items-center justify-between text-xs font-medium text-zinc-500 dark:text-zinc-400">
                            <span>Folders</span>
                            <Layers className="h-4 w-4 text-fuchsia-400" />
                        </div>
                        <div className="mt-2 text-2xl font-semibold">{folders.length}</div>
                        <div className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">Organized vault directories</div>
                    </div>

                    <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="flex items-center justify-between text-xs font-medium text-zinc-500 dark:text-zinc-400">
                            <span>API Tokens</span>
                            <KeyRound className="h-4 w-4 text-zinc-400" />
                        </div>
                        <div className="mt-2 text-2xl font-semibold">{stats.api_tokens_count}</div>
                        <div className="mt-1 text-xs text-zinc-500 dark:text-zinc-400">
                            <Link href="/api-tokens" className="text-violet-600 hover:underline dark:text-violet-400">
                                Manage MCP & capture keys
                            </Link>
                        </div>
                    </div>
                </section>

                <div className="grid grid-cols-1 gap-6 lg:grid-cols-2">
                    <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="mb-4 flex items-center justify-between">
                            <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">Recent Notes</h2>
                            <Link
                                href={vaultPath('/notes', currentVault)}
                                className="text-xs font-medium text-violet-600 hover:underline dark:text-violet-400"
                            >
                                View all
                            </Link>
                        </div>

                        {recent_notes.length === 0 ? (
                            <p className="py-6 text-center text-sm text-zinc-500 dark:text-zinc-400">
                                No notes indexed yet. Create your first note or run Rebuild Index.
                            </p>
                        ) : (
                            <ul className="divide-y divide-zinc-100 dark:divide-zinc-800/70">
                                {recent_notes.map((note) => (
                                    <li key={note.id} className="py-2.5 first:pt-0 last:pb-0">
                                        <Link
                                            href={vaultPath(`/notes/${note.id}`, currentVault)}
                                            className="group flex items-start justify-between gap-3"
                                        >
                                            <div className="min-w-0">
                                                <div className="truncate text-sm font-medium text-zinc-900 group-hover:text-violet-600 dark:text-zinc-100 dark:group-hover:text-violet-400">
                                                    {note.title}
                                                </div>
                                                <div className="mt-0.5 truncate font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                                                    {note.path}
                                                </div>
                                            </div>
                                            <span className="shrink-0 text-xs text-zinc-400">
                                                {formatShortDate(note.modified_at)}
                                            </span>
                                        </Link>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>

                    <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="mb-4 flex items-center justify-between">
                            <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">Upcoming Tasks</h2>
                            <Link
                                href={vaultPath('/tasks', currentVault)}
                                className="text-xs font-medium text-violet-600 hover:underline dark:text-violet-400"
                            >
                                Open board
                            </Link>
                        </div>

                        {upcoming_tasks.length === 0 ? (
                            <p className="py-6 text-center text-sm text-zinc-500 dark:text-zinc-400">
                                No open tasks found in the vault.
                            </p>
                        ) : (
                            <ul className="divide-y divide-zinc-100 dark:divide-zinc-800/70">
                                {upcoming_tasks.map((task) => (
                                    <li key={task.id} className="py-2.5 first:pt-0 last:pb-0">
                                        <div className="flex items-start justify-between gap-3">
                                            <div className="min-w-0">
                                                <p className="text-sm text-zinc-900 dark:text-zinc-100">{task.text}</p>
                                                <Link
                                                    href={vaultPath(`/notes/${task.note_id}`, currentVault)}
                                                    className="mt-0.5 inline-block truncate font-mono text-[11px] text-zinc-500 hover:text-violet-500 dark:text-zinc-400"
                                                >
                                                    {task.note_title} :{task.line}
                                                </Link>
                                            </div>
                                            <div className="flex shrink-0 items-center gap-1.5">
                                                <span
                                                    className={`rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase ${priorityBadge(task.priority)}`}
                                                >
                                                    {task.priority}
                                                </span>
                                                {task.due_on && (
                                                    <span className="inline-flex items-center gap-1 rounded border border-zinc-200 px-1.5 py-0.5 font-mono text-[10px] text-zinc-500 dark:border-zinc-800 dark:text-zinc-400">
                                                        <Calendar className="h-2.5 w-2.5" />
                                                        <span>{task.due_on}</span>
                                                    </span>
                                                )}
                                            </div>
                                        </div>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>
                </div>

                {folders.length > 0 && (
                    <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <h2 className="mb-3 text-sm font-semibold text-zinc-900 dark:text-zinc-100">Folders</h2>
                        <div className="flex flex-wrap gap-2">
                            {folders.map((entry) => (
                                <Link
                                    key={entry.folder || 'root'}
                                    href={vaultPath(
                                        entry.folder ? `/notes?folder=${encodeURIComponent(entry.folder)}` : '/notes',
                                        currentVault,
                                    )}
                                    className="inline-flex items-center gap-2 rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-1.5 text-xs font-medium text-zinc-700 transition hover:border-violet-500/50 hover:text-violet-600 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-300 dark:hover:text-violet-300"
                                >
                                    <Folder className="h-3.5 w-3.5 text-violet-400" />
                                    <span className="font-mono">{entry.folder || 'root'}</span>
                                    <span className="rounded bg-zinc-200 px-1.5 py-0.5 text-[10px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400">
                                        {entry.count}
                                    </span>
                                </Link>
                            ))}
                        </div>
                    </section>
                )}
            </div>
        </AppLayout>
    );
}
