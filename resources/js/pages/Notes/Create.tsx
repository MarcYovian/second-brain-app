import { Head, Link, useForm } from '@inertiajs/react';
import { ArrowLeft, Columns2, Eye, Pencil, Save } from 'lucide-react';
import { useEffect, useState } from 'react';
import type { FormEvent } from 'react';

import MarkdownView from '../../components/MarkdownView';
import AppLayout from '../../layouts/AppLayout';
import { useCurrentVault, vaultPath } from '../../lib/vaultRoutes';
import type { NotesCreateProps } from '../../types';

type ViewMode = 'write' | 'split' | 'preview';

export default function NotesCreate({ folders, default_folder }: NotesCreateProps) {
    const currentVault = useCurrentVault();
    const initialFolder = default_folder || folders[0] || '00_raw/inbox';
    const [selectedFolder, setSelectedFolder] = useState(initialFolder);
    const [viewMode, setViewMode] = useState<ViewMode>('split');

    const { data, setData, post, processing, errors } = useForm({
        path: initialFolder ? `${initialFolder}/untitled-note.md` : 'untitled-note.md',
        title: '',
        content: '# New Note\n\nWrite Markdown here. Use [[wikilinks]], #tags, and - [ ] tasks.\n',
    });

    function handleFolderPreset(folder: string) {
        setSelectedFolder(folder);
        const filename = data.path.split('/').pop() || 'untitled-note.md';
        setData('path', folder ? `${folder}/${filename}` : filename);
    }

    function submitNote() {
        post(vaultPath('/notes', currentVault));
    }

    function handleSubmit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        submitNote();
    }

    useEffect(() => {
        function onKeyDown(event: KeyboardEvent) {
            if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 's') {
                event.preventDefault();
                if (!processing) {
                    post(vaultPath('/notes', currentVault));
                }
            }
        }
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    }, [processing, post, currentVault]);

    return (
        <AppLayout>
            <Head title="New Note" />

            <form onSubmit={handleSubmit} className="mx-auto max-w-6xl space-y-5">
                <header className="flex flex-wrap items-center justify-between gap-3">
                    <div className="flex items-center gap-3">
                        <Link
                            href={vaultPath('/notes', currentVault)}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900"
                        >
                            <ArrowLeft className="h-3.5 w-3.5" />
                            <span>Back</span>
                        </Link>
                        <h1 className="text-xl font-semibold text-zinc-900 dark:text-zinc-100">Create Note</h1>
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
                            <span>{processing ? 'Saving...' : 'Create Note'}</span>
                        </button>
                    </div>
                </header>

                <div className="grid grid-cols-1 gap-4 rounded-xl border border-zinc-200 bg-white p-4 md:grid-cols-3 dark:border-zinc-800 dark:bg-zinc-900/70">
                    <div>
                        <label
                            htmlFor="folder-preset"
                            className="mb-1 block text-xs font-medium text-zinc-500 dark:text-zinc-400"
                        >
                            Folder Preset
                        </label>
                        <select
                            id="folder-preset"
                            value={selectedFolder}
                            onChange={(event) => handleFolderPreset(event.target.value)}
                            className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                        >
                            {folders.map((folder) => (
                                <option key={folder} value={folder}>
                                    {folder || 'root'}
                                </option>
                            ))}
                        </select>
                    </div>

                    <div>
                        <label
                            htmlFor="note-path"
                            className="mb-1 block text-xs font-medium text-zinc-500 dark:text-zinc-400"
                        >
                            Vault Path (.md)
                        </label>
                        <input
                            id="note-path"
                            type="text"
                            required
                            value={data.path}
                            onChange={(event) => setData('path', event.target.value)}
                            placeholder="02_wiki/architecture-notes.md"
                            className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 font-mono text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                        />
                        {errors.path && <p className="mt-1 text-xs text-rose-500">{errors.path}</p>}
                    </div>

                    <div>
                        <label
                            htmlFor="note-title"
                            className="mb-1 block text-xs font-medium text-zinc-500 dark:text-zinc-400"
                        >
                            Optional Title (Frontmatter)
                        </label>
                        <input
                            id="note-title"
                            type="text"
                            value={data.title}
                            onChange={(event) => setData('title', event.target.value)}
                            placeholder="Inferred from filename or H1 if blank"
                            className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                        />
                        {errors.title && <p className="mt-1 text-xs text-rose-500">{errors.title}</p>}
                    </div>
                </div>

                <div className={`grid gap-4 ${viewMode === 'split' ? 'grid-cols-1 lg:grid-cols-2' : 'grid-cols-1'}`}>
                    {viewMode !== 'preview' && (
                        <div className="flex flex-col rounded-xl border border-zinc-200 bg-white dark:border-zinc-800 dark:bg-zinc-900/70">
                            <div className="flex items-center justify-between border-b border-zinc-200 px-4 py-2 text-xs text-zinc-500 dark:border-zinc-800 dark:text-zinc-400">
                                <span>Markdown Source</span>
                                <span className="font-mono">Ctrl+S / Cmd+S to save</span>
                            </div>
                            <textarea
                                value={data.content}
                                onChange={(event) => setData('content', event.target.value)}
                                rows={20}
                                className="min-h-[460px] w-full flex-1 resize-y bg-transparent p-4 font-mono text-sm text-zinc-900 outline-none dark:text-zinc-100"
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
                            <MarkdownView content={data.content} />
                        </div>
                    )}
                </div>
            </form>
        </AppLayout>
    );
}
