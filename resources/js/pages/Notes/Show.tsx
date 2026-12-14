import { Head, Link, router } from '@inertiajs/react';
import {
    AlertTriangle,
    ArrowDownLeft,
    ArrowUpRight,
    CheckCircle2,
    Circle,
    Clock,
    Edit3,
    Folder,
    ListTodo,
    Tag,
    Trash2,
} from 'lucide-react';
import { useMemo, useState } from 'react';

import MarkdownView from '../../components/MarkdownView';
import NoteTree from '../../components/NoteTree';
import AppLayout from '../../layouts/AppLayout';
import { useCurrentVault, vaultPath } from '../../lib/vaultRoutes';
import type { NoteTreeItem, NotesShowProps, TaskStatus } from '../../types';

function deriveFolder(path: string): string {
    const idx = path.lastIndexOf('/');
    return idx === -1 ? '' : path.slice(0, idx);
}

function nextTaskStatus(status: TaskStatus): TaskStatus {
    if (status === 'todo') {
        return 'in_progress';
    }
    if (status === 'in_progress') {
        return 'done';
    }
    return 'todo';
}

export default function NotesShow({
    note,
    content,
    missing_on_disk,
    outlinks,
    backlinks,
    tasks,
    note_map,
}: NotesShowProps) {
    const currentVault = useCurrentVault();
    const [confirmDelete, setConfirmDelete] = useState(false);
    const [deleting, setDeleting] = useState(false);

    const treeItems: NoteTreeItem[] = useMemo(
        () =>
            note_map.map((item) => ({
                id: item.id,
                path: item.path,
                title: item.title,
                folder: deriveFolder(item.path),
            })),
        [note_map],
    );

    function handleDelete() {
        setDeleting(true);
        router.delete(vaultPath(`/notes/${note.id}`, currentVault), {
            onFinish: () => setDeleting(false),
        });
    }

    function cycleTaskStatus(taskId: number, currentStatus: TaskStatus) {
        router.put(
            vaultPath(`/tasks/${taskId}`, currentVault),
            { status: nextTaskStatus(currentStatus) },
            { preserveScroll: true },
        );
    }

    return (
        <AppLayout>
            <Head title={note.title} />

            <div className="mx-auto flex max-w-[1440px] flex-col gap-6 xl:flex-row">
                <aside className="hidden h-[calc(100vh-8rem)] w-64 shrink-0 flex-col rounded-xl border border-zinc-200 bg-white p-3 xl:flex dark:border-zinc-800 dark:bg-zinc-900/60">
                    <div className="mb-2 flex items-center justify-between px-1">
                        <span className="text-xs font-semibold tracking-wider text-zinc-500 uppercase dark:text-zinc-400">
                            Vault Explorer
                        </span>
                        <span className="font-mono text-[11px] text-zinc-400">{treeItems.length}</span>
                    </div>
                    <NoteTree notes={treeItems} activeNoteId={note.id} activeFolder={note.folder} />
                </aside>

                <article className="min-w-0 flex-1 space-y-5">
                    <header className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="flex flex-wrap items-start justify-between gap-4">
                            <div className="min-w-0 space-y-1.5">
                                <div className="flex flex-wrap items-center gap-2 text-xs text-zinc-500 dark:text-zinc-400">
                                    <Link href={vaultPath('/notes', currentVault)} className="hover:text-violet-500">
                                        Notes
                                    </Link>
                                    <span>/</span>
                                    <span className="inline-flex items-center gap-1 font-mono">
                                        <Folder className="h-3 w-3" />
                                        <span>{note.path}</span>
                                    </span>
                                </div>
                                <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                                    {note.title}
                                </h1>
                                {note.tags.length > 0 && (
                                    <div className="flex flex-wrap gap-1.5 pt-1">
                                        {note.tags.map((tag) => (
                                            <Link
                                                key={tag}
                                                href={vaultPath(`/notes?tag=${encodeURIComponent(tag)}`, currentVault)}
                                                className="inline-flex items-center gap-1 rounded-full bg-emerald-500/10 px-2.5 py-0.5 text-xs font-medium text-emerald-700 hover:bg-emerald-500/20 dark:text-emerald-300"
                                            >
                                                <Tag className="h-3 w-3" />
                                                <span>#{tag}</span>
                                            </Link>
                                        ))}
                                    </div>
                                )}
                            </div>

                            <div className="flex flex-wrap items-center gap-2">
                                <Link
                                    href={vaultPath(`/notes/${note.id}/edit`, currentVault)}
                                    className="inline-flex items-center gap-1.5 rounded-lg bg-violet-600 px-3.5 py-2 text-xs font-medium text-white transition hover:bg-violet-500"
                                >
                                    <Edit3 className="h-3.5 w-3.5" />
                                    <span>Edit</span>
                                </Link>

                                {!confirmDelete ? (
                                    <button
                                        type="button"
                                        onClick={() => setConfirmDelete(true)}
                                        className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-2 text-xs font-medium text-rose-600 transition hover:bg-rose-500/10 dark:border-zinc-800 dark:text-rose-400"
                                    >
                                        <Trash2 className="h-3.5 w-3.5" />
                                        <span>Delete</span>
                                    </button>
                                ) : (
                                    <div className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1">
                                        <button
                                            type="button"
                                            disabled={deleting}
                                            onClick={handleDelete}
                                            className="rounded bg-rose-600 px-2 py-1 text-xs font-medium text-white hover:bg-rose-500 disabled:opacity-50"
                                        >
                                            {deleting ? 'Deleting...' : 'Confirm Delete'}
                                        </button>
                                        <button
                                            type="button"
                                            onClick={() => setConfirmDelete(false)}
                                            className="px-2 py-1 text-xs text-zinc-600 hover:text-zinc-900 dark:text-zinc-300 dark:hover:text-white"
                                        >
                                            Cancel
                                        </button>
                                    </div>
                                )}
                            </div>
                        </div>
                    </header>

                    {missing_on_disk && (
                        <div className="flex items-center gap-3 rounded-xl border border-amber-500/40 bg-amber-500/10 px-4 py-3 text-sm text-amber-800 dark:text-amber-200">
                            <AlertTriangle className="h-4 w-4 shrink-0" />
                            <span>
                                This note file is currently missing on disk. Run Rebuild Index or edit and save to
                                restore it.
                            </span>
                        </div>
                    )}

                    <div className="rounded-xl border border-zinc-200 bg-white p-6 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <MarkdownView content={content} frontmatter={note.frontmatter} noteMap={note_map} />
                    </div>
                </article>

                <aside className="w-full shrink-0 space-y-4 xl:w-80">
                    <section className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <h2 className="mb-2.5 text-xs font-semibold tracking-wider text-zinc-500 uppercase dark:text-zinc-400">
                            Metadata
                        </h2>
                        <dl className="space-y-1.5 text-xs">
                            <div className="flex justify-between gap-2">
                                <dt className="text-zinc-500 dark:text-zinc-400">Folder</dt>
                                <dd className="font-mono text-zinc-800 dark:text-zinc-200">{note.folder || 'root'}</dd>
                            </div>
                            <div className="flex justify-between gap-2">
                                <dt className="text-zinc-500 dark:text-zinc-400">Modified</dt>
                                <dd className="font-mono text-zinc-800 dark:text-zinc-200">
                                    {note.modified_at.slice(0, 10)}
                                </dd>
                            </div>
                            <div className="flex justify-between gap-2">
                                <dt className="text-zinc-500 dark:text-zinc-400">Indexed</dt>
                                <dd className="font-mono text-zinc-800 dark:text-zinc-200">
                                    {note.indexed_at.slice(0, 10)}
                                </dd>
                            </div>
                        </dl>
                    </section>

                    <section className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <h2 className="mb-2.5 flex items-center justify-between text-xs font-semibold tracking-wider text-zinc-500 uppercase dark:text-zinc-400">
                            <span className="inline-flex items-center gap-1.5">
                                <ArrowDownLeft className="h-3.5 w-3.5 text-violet-400" />
                                <span>Backlinks</span>
                            </span>
                            <span>{backlinks.length}</span>
                        </h2>
                        {backlinks.length === 0 ? (
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">No incoming links yet.</p>
                        ) : (
                            <ul className="space-y-2">
                                {backlinks.map((link) => (
                                    <li
                                        key={link.id}
                                        className="rounded-lg border border-zinc-100 p-2 dark:border-zinc-800"
                                    >
                                        <Link
                                            href={vaultPath(`/notes/${link.source_note_id}`, currentVault)}
                                            className="text-xs font-semibold text-violet-600 hover:underline dark:text-violet-400"
                                        >
                                            {link.source_title}
                                        </Link>
                                        <p className="mt-0.5 line-clamp-2 text-[11px] text-zinc-500 dark:text-zinc-400">
                                            L{link.line}: {link.context}
                                        </p>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>

                    <section className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <h2 className="mb-2.5 flex items-center justify-between text-xs font-semibold tracking-wider text-zinc-500 uppercase dark:text-zinc-400">
                            <span className="inline-flex items-center gap-1.5">
                                <ArrowUpRight className="h-3.5 w-3.5 text-sky-400" />
                                <span>Outlinks</span>
                            </span>
                            <span>{outlinks.length}</span>
                        </h2>
                        {outlinks.length === 0 ? (
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">No outgoing links.</p>
                        ) : (
                            <ul className="space-y-1.5">
                                {outlinks.map((link) => (
                                    <li key={link.id} className="text-xs">
                                        {link.target_note_id ? (
                                            <Link
                                                href={vaultPath(`/notes/${link.target_note_id}`, currentVault)}
                                                className="inline-flex items-center gap-1 font-medium text-violet-600 hover:underline dark:text-violet-400"
                                            >
                                                <span>{link.target_title || link.target_path}</span>
                                            </Link>
                                        ) : (
                                            <span className="font-mono text-zinc-500 dark:text-zinc-400">
                                                [[{link.target_path}]] (unresolved)
                                            </span>
                                        )}
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>

                    <section className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <h2 className="mb-2.5 flex items-center justify-between text-xs font-semibold tracking-wider text-zinc-500 uppercase dark:text-zinc-400">
                            <span className="inline-flex items-center gap-1.5">
                                <ListTodo className="h-3.5 w-3.5 text-emerald-400" />
                                <span>Note Tasks</span>
                            </span>
                            <span>{tasks.length}</span>
                        </h2>
                        {tasks.length === 0 ? (
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">No tasks in this note.</p>
                        ) : (
                            <ul className="space-y-2">
                                {tasks.map((task) => (
                                    <li key={task.id} className="flex items-start gap-2 text-xs">
                                        <button
                                            type="button"
                                            onClick={() => cycleTaskStatus(task.id, task.status)}
                                            className="mt-0.5 shrink-0 text-zinc-400 hover:text-violet-500"
                                            title={`Status: ${task.status} (click to cycle)`}
                                        >
                                            {task.status === 'done' ? (
                                                <CheckCircle2 className="h-4 w-4 text-emerald-500" />
                                            ) : task.status === 'in_progress' ? (
                                                <Clock className="h-4 w-4 text-amber-500" />
                                            ) : (
                                                <Circle className="h-4 w-4" />
                                            )}
                                        </button>
                                        <span
                                            className={
                                                task.status === 'done'
                                                    ? 'text-zinc-400 line-through'
                                                    : 'text-zinc-800 dark:text-zinc-200'
                                            }
                                        >
                                            {task.text}
                                        </span>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </section>
                </aside>
            </div>
        </AppLayout>
    );
}
