import { Head, Link, useForm } from '@inertiajs/react';
import { ArrowLeft, Columns2, Eye, Pencil, Save } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { FormEvent } from 'react';

import MarkdownView from '../../components/MarkdownView';
import AppLayout from '../../layouts/AppLayout';
import { useCurrentVault, vaultPath } from '../../lib/vaultRoutes';
import type { NotesEditProps } from '../../types';

type ViewMode = 'write' | 'split' | 'preview';

export default function NotesEdit({ note, content, missing_on_disk }: NotesEditProps) {
    const currentVault = useCurrentVault();
    const [viewMode, setViewMode] = useState<ViewMode>('split');
    const { data, setData, put, processing, errors, isDirty } = useForm({
        content,
    });

    function handleSubmit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        put(vaultPath(`/notes/${note.id}`, currentVault));
    }

    useEffect(() => {
        function onKeyDown(event: KeyboardEvent) {
            if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
                event.preventDefault();
                if (!processing) {
                    put(vaultPath(`/notes/${note.id}`, currentVault));
                }
            }
        }
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    }, [processing, put, note.id, currentVault]);

    return (
        <AppLayout>
            <Head title={`Edit: ${note.title}`} />

            <form onSubmit={handleSubmit} className="mx-auto max-w-6xl space-y-4">
                <header className="flex flex-wrap items-center justify-between gap-3">
                    <div className="flex items-center gap-3">
                        <Link
                            href={vaultPath(`/notes/${note.id}`, currentVault)}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900"
                        >
                            <ArrowLeft className="h-3.5 w-3.5" />
                            <span>Back to Note</span>
                        </Link>
                        <div>
                            <h1 className="text-lg font-semibold text-zinc-900 dark:text-zinc-100">
                                {note.title}
                                {isDirty && <span className="ml-2 text-xs font-normal text-amber-500">(unsaved)</span>}
                            </h1>
                            <p className="font-mono text-xs text-zinc-500 dark:text-zinc-400">{note.path}</p>
                        </div>
                    </div>

                    <div className="flex items-center gap-2">
                        <div className="inline-flex rounded-lg border border-zinc-200 bg-white p-0.5 dark:border-zinc-800 dark:bg-zinc-900">
                            {(
                                [
                                    { key: 'write', label: 'Write', icon: Pencil },
                                    { key: 'split', label: 'Split', icon: Columns2 },
                                    { key: 'preview', label: 'Preview', icon: Eye },
                                ] as const
                            ).map(({ key, label, icon: Icon }) => (
                                <button
                                    key={key}
                                    type="button"
                                    onClick={() => setViewMode(key)}
                                    className={`inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs font-medium transition ${
                                        viewMode === key
                                            ? 'bg-violet-600 text-white'
                                            : 'text-zinc-600 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100'
                                    }`}
                                >
                                    <Icon className="h-3.5 w-3.5" />
                                    <span>{label}</span>
                                </button>
                            ))}
                        </div>

                        <button
                            type="submit"
                            disabled={processing}
                            className="inline-flex items-center gap-2 rounded-lg bg-violet-600 px-4 py-2 text-sm font-medium text-white transition hover:bg-violet-500 disabled:opacity-50"
                        >
                            <Save className="h-4 w-4" />
                            <span>{processing ? 'Saving...' : 'Save Changes'}</span>
                        </button>
                    </div>
                </header>

                {missing_on_disk && (
                    <div className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-800 dark:text-amber-200">
                        Original file was missing on disk. Saving will recreate {note.path}.
                    </div>
                )}

                <div className={`grid gap-4 ${viewMode === 'split' ? 'grid-cols-1 lg:grid-cols-2' : 'grid-cols-1'}`}>
                    {viewMode !== 'preview' && (
                        <div className="flex flex-col rounded-xl border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900/70">
                            <div className="flex items-center justify-between border-b border-zinc-200 px-4 py-2 text-xs text-zinc-500 dark:border-zinc-800 dark:text-zinc-400">
                                <span>Markdown Editor</span>
                                <span className="font-mono">Ctrl+S / Cmd+S to save</span>
                            </div>
                            <textarea
                                value={data.content}
                                onChange={(event) => setData('content', event.target.value)}
                                rows={24}
                                className="min-h-[540px] w-full flex-1 resize-y bg-transparent p-4 font-mono text-sm text-zinc-900 outline-none dark:text-zinc-100"
                            />
                            {errors.content && (
                                <p className="border-t border-zinc-200 px-4 py-2 text-xs text-rose-500 dark:border-zinc-800">
                                    {errors.content}
                                </p>
                            )}
                        </div>
                    )}

                    {viewMode !== 'write' && (
                        <div className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                            <div className="mb-3 border-b border-zinc-200 pb-2 text-xs font-medium text-zinc-500 dark:border-zinc-800 dark:text-zinc-400">
                                Live Preview
                            </div>
                            <MarkdownView content={data.content} frontmatter={note.frontmatter} />
                        </div>
                    )}
                </div>
            </form>
        </AppLayout>
    );
}
