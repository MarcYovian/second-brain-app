import { Head, router } from '@inertiajs/react';
import { Filter, Search, X } from 'lucide-react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import KanbanBoard from '../../components/KanbanBoard';
import AppLayout from '../../layouts/AppLayout';
import { useCurrentVault, vaultPath } from '../../lib/vaultRoutes';
import type { TaskPriority, TasksIndexProps } from '../../types';

export default function TasksIndex({ tasks, filters, folders }: TasksIndexProps) {
    const currentVault = useCurrentVault();
    const [q, setQ] = useState(filters.q ?? '');
    const [priority, setPriority] = useState<string>(filters.priority ?? '');
    const [folder, setFolder] = useState(filters.folder ?? '');

    function applyFilters(next: { q?: string; priority?: string; folder?: string }) {
        const params: Record<string, string> = {};
        const nextQ = (next.q ?? q).trim();
        const nextPriority = (next.priority ?? priority).trim();
        const nextFolder = (next.folder ?? folder).trim();
        if (nextQ) {
            params.q = nextQ;
        }
        if (nextPriority) {
            params.priority = nextPriority as TaskPriority;
        }
        if (nextFolder) {
            params.folder = nextFolder;
        }
        router.get(vaultPath('/tasks', currentVault), params, { preserveState: true, replace: true });
    }

    function handleSubmit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        applyFilters({});
    }

    function clearFilters() {
        setQ('');
        setPriority('');
        setFolder('');
        router.get(vaultPath('/tasks', currentVault), {}, { preserveState: true, replace: true });
    }

    const hasFilters = Boolean(filters.q || filters.priority || filters.folder);

    return (
        <AppLayout>
            <Head title="Task Board" />

            <div className="mx-auto max-w-7xl space-y-5">
                <header>
                    <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                        Task Board
                    </h1>
                    <p className="mt-0.5 text-sm text-zinc-500 dark:text-zinc-400">
                        Drag cards or use arrow controls to toggle real Markdown checkboxes directly in your vault.
                    </p>
                </header>

                <form
                    onSubmit={handleSubmit}
                    className="flex flex-wrap items-center gap-2.5 rounded-xl border border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-900/60"
                >
                    <div className="relative min-w-[200px] flex-1">
                        <Search className="pointer-events-none absolute top-2.5 left-3 h-4 w-4 text-zinc-400" />
                        <input
                            type="text"
                            value={q}
                            onChange={(event) => setQ(event.target.value)}
                            placeholder="Filter tasks by text or source note..."
                            className="w-full rounded-lg border border-zinc-200 bg-zinc-50 py-1.5 pr-3 pl-9 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                        />
                    </div>

                    <select
                        value={priority}
                        onChange={(event) => {
                            const val = event.target.value;
                            setPriority(val);
                            applyFilters({ priority: val });
                        }}
                        aria-label="Filter by priority"
                        className="rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-1.5 text-sm text-zinc-800 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-200"
                    >
                        <option value="">All priorities</option>
                        <option value="high">High priority</option>
                        <option value="medium">Medium priority</option>
                        <option value="low">Low priority</option>
                    </select>

                    <select
                        value={folder}
                        onChange={(event) => {
                            const val = event.target.value;
                            setFolder(val);
                            applyFilters({ folder: val });
                        }}
                        aria-label="Filter by folder"
                        className="rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-1.5 text-sm text-zinc-800 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-200"
                    >
                        <option value="">All folders</option>
                        {folders.map((f) => (
                            <option key={f} value={f}>
                                {f || 'root'}
                            </option>
                        ))}
                    </select>

                    <button
                        type="submit"
                        className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-zinc-100 px-3 py-1.5 text-sm font-medium text-zinc-700 hover:bg-zinc-200 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-200 dark:hover:bg-zinc-700"
                    >
                        <Filter className="h-3.5 w-3.5" />
                        <span>Filter</span>
                    </button>

                    {hasFilters && (
                        <button
                            type="button"
                            onClick={clearFilters}
                            className="inline-flex items-center gap-1 rounded-lg px-2.5 py-1.5 text-xs font-medium text-zinc-500 hover:bg-zinc-100 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
                        >
                            <X className="h-3.5 w-3.5" />
                            <span>Clear</span>
                        </button>
                    )}
                </form>

                <KanbanBoard tasks={tasks} />
            </div>
        </AppLayout>
    );
}
