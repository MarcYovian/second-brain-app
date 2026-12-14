import { Head, Link, router } from '@inertiajs/react';
import { FilePlus2, FileText, Filter, Folder, Search, Tag, X } from 'lucide-react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import NoteTree from '../../components/NoteTree';
import AppLayout from '../../layouts/AppLayout';
import { useCurrentVault, vaultPath } from '../../lib/vaultRoutes';
import type { NotesIndexProps } from '../../types';

export default function NotesIndex({ notes, all_notes_tree, folders, tags, filters }: NotesIndexProps) {
    const currentVault = useCurrentVault();
    const [q, setQ] = useState(filters.q ?? '');
    const [folder, setFolder] = useState(filters.folder ?? '');
    const [tag, setTag] = useState(filters.tag ?? '');

    function applyFilters(next: { q?: string; folder?: string; tag?: string }) {
        const params: Record<string, string> = {};
        const nextQ = (next.q ?? q).trim();
        const nextFolder = (next.folder ?? folder).trim();
        const nextTag = (next.tag ?? tag).trim();
        if (nextQ) {
            params.q = nextQ;
        }
        if (nextFolder) {
            params.folder = nextFolder;
        }
        if (nextTag) {
            params.tag = nextTag;
        }
        router.get(vaultPath('/notes', currentVault), params, { preserveState: true, replace: true });
    }

    function handleSearchSubmit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        applyFilters({});
    }

    function clearFilters() {
        setQ('');
        setFolder('');
        setTag('');
        router.get(vaultPath('/notes', currentVault), {}, { preserveState: true, replace: true });
    }

    const hasFilters = Boolean(filters.q || filters.folder || filters.tag);

    return (
        <AppLayout>
            <Head title="Notes" />

            <div className="mx-auto flex max-w-7xl flex-col gap-6 lg:flex-row">
                <aside className="hidden h-[calc(100vh-8rem)] w-68 shrink-0 flex-col rounded-xl border border-zinc-200 bg-white p-3 lg:flex dark:border-zinc-800 dark:bg-zinc-900/60">
                    <div className="mb-2 flex items-center justify-between px-1">
                        <span className="text-xs font-semibold tracking-wider text-zinc-500 uppercase dark:text-zinc-400">
                            Vault Explorer
                        </span>
                        <span className="font-mono text-[11px] text-zinc-400">{all_notes_tree.length}</span>
                    </div>
                    <NoteTree notes={all_notes_tree} activeFolder={filters.folder} />
                </aside>

                <div className="min-w-0 flex-1 space-y-5">
                    <header className="flex flex-wrap items-center justify-between gap-3">
                        <div>
                            <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                                Notes
                            </h1>
                            <p className="mt-0.5 text-sm text-zinc-500 dark:text-zinc-400">
                                {notes.length} note{notes.length === 1 ? '' : 's'} shown
                                {filters.folder ? ` in ${filters.folder}` : ''}
                                {filters.tag ? ` tagged #${filters.tag}` : ''}
                            </p>
                        </div>
                        <Link
                            href={vaultPath(
                                filters.folder
                                    ? `/notes/create?folder=${encodeURIComponent(filters.folder)}`
                                    : '/notes/create',
                                currentVault,
                            )}
                            className="inline-flex items-center gap-2 rounded-lg bg-violet-600 px-3.5 py-2 text-sm font-medium text-white transition hover:bg-violet-500"
                        >
                            <FilePlus2 className="h-4 w-4" />
                            <span>New Note</span>
                        </Link>
                    </header>

                    <form
                        onSubmit={handleSearchSubmit}
                        className="flex flex-wrap items-center gap-2.5 rounded-xl border border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-900/60"
                    >
                        <div className="relative min-w-[200px] flex-1">
                            <Search className="pointer-events-none absolute top-2.5 left-3 h-4 w-4 text-zinc-400" />
                            <input
                                type="text"
                                value={q}
                                onChange={(event) => setQ(event.target.value)}
                                placeholder="Filter by title or path..."
                                className="w-full rounded-lg border border-zinc-200 bg-zinc-50 py-1.5 pr-3 pl-9 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                        </div>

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

                        <select
                            value={tag}
                            onChange={(event) => {
                                const val = event.target.value;
                                setTag(val);
                                applyFilters({ tag: val });
                            }}
                            aria-label="Filter by tag"
                            className="rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-1.5 text-sm text-zinc-800 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-200"
                        >
                            <option value="">All tags</option>
                            {tags.map((t) => (
                                <option key={t} value={t}>
                                    #{t}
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

                    {notes.length === 0 ? (
                        <div className="rounded-xl border border-dashed border-zinc-300 px-6 py-12 text-center dark:border-zinc-800">
                            <p className="text-sm text-zinc-500 dark:text-zinc-400">
                                No notes matched the current filters.
                            </p>
                        </div>
                    ) : (
                        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                            {notes.map((note) => (
                                <Link
                                    key={note.id}
                                    href={vaultPath(`/notes/${note.id}`, currentVault)}
                                    className="group flex flex-col justify-between rounded-xl border border-zinc-200 bg-white p-4 transition hover:border-violet-500/50 dark:border-zinc-800 dark:bg-zinc-900/70"
                                >
                                    <div>
                                        <div className="flex items-start justify-between gap-2">
                                            <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 group-hover:text-violet-600 dark:text-zinc-100 dark:group-hover:text-violet-300">
                                                <FileText className="h-4 w-4 shrink-0 text-violet-400" />
                                                <span className="truncate">{note.title}</span>
                                            </h2>
                                        </div>
                                        <div className="mt-1 flex items-center gap-1.5 font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                                            <Folder className="h-3 w-3 shrink-0" />
                                            <span className="truncate">{note.path}</span>
                                        </div>
                                    </div>

                                    {note.tags.length > 0 && (
                                        <div className="mt-3 flex flex-wrap gap-1.5">
                                            {note.tags.map((t) => (
                                                <span
                                                    key={t}
                                                    className="inline-flex items-center gap-1 rounded-full bg-emerald-500/10 px-2 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300"
                                                >
                                                    <Tag className="h-2.5 w-2.5" />
                                                    <span>#{t}</span>
                                                </span>
                                            ))}
                                        </div>
                                    )}
                                </Link>
                            ))}
                        </div>
                    )}
                </div>
            </div>
        </AppLayout>
    );
}
