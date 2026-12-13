import { Head } from '@inertiajs/react';
import { AlertTriangle, Search } from 'lucide-react';
import { useState } from 'react';

import GraphCanvas from '../../components/GraphCanvas';
import AppLayout from '../../layouts/AppLayout';
import type { GraphShowProps } from '../../types';

export default function GraphShow({ nodes, edges, broken_links_count, folders }: GraphShowProps) {
    const [searchQuery, setSearchQuery] = useState('');
    const [selectedFolder, setSelectedFolder] = useState('');

    return (
        <AppLayout>
            <Head title="Knowledge Graph" />

            <div className="mx-auto max-w-7xl space-y-4">
                <header className="flex flex-wrap items-center justify-between gap-4">
                    <div>
                        <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                            Knowledge Graph
                        </h1>
                        <p className="mt-0.5 text-sm text-zinc-500 dark:text-zinc-400">
                            {nodes.length} nodes, {edges.length} resolved links
                            {broken_links_count > 0 ? ` (${broken_links_count} unresolved)` : ''}. Drag nodes, scroll to
                            zoom, click a node to open.
                        </p>
                    </div>

                    {broken_links_count > 0 && (
                        <div className="inline-flex items-center gap-1.5 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-1.5 text-xs font-medium text-amber-700 dark:text-amber-300">
                            <AlertTriangle className="h-3.5 w-3.5" />
                            <span>{broken_links_count} broken wikilinks</span>
                        </div>
                    )}
                </header>

                <div className="flex flex-wrap items-center gap-3 rounded-xl border border-zinc-200 bg-white p-3 dark:border-zinc-800 dark:bg-zinc-900/60">
                    <div className="relative min-w-[220px] flex-1">
                        <Search className="pointer-events-none absolute top-2.5 left-3 h-4 w-4 text-zinc-400" />
                        <input
                            type="text"
                            value={searchQuery}
                            onChange={(event) => setSearchQuery(event.target.value)}
                            placeholder="Highlight nodes by title or path..."
                            className="w-full rounded-lg border border-zinc-200 bg-zinc-50 py-1.5 pr-3 pl-9 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                        />
                    </div>

                    <select
                        value={selectedFolder}
                        onChange={(event) => setSelectedFolder(event.target.value)}
                        aria-label="Filter graph by folder"
                        className="rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-1.5 text-sm text-zinc-800 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-200"
                    >
                        <option value="">All folders</option>
                        {folders.map((folder) => (
                            <option key={folder} value={folder}>
                                {folder || 'root'}
                            </option>
                        ))}
                    </select>
                </div>

                {nodes.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-zinc-300 px-6 py-16 text-center text-sm text-zinc-500 dark:border-zinc-800 dark:text-zinc-400">
                        No notes indexed yet. Create notes with [[wikilinks]] to populate the graph.
                    </div>
                ) : (
                    <GraphCanvas
                        nodes={nodes}
                        edges={edges}
                        searchQuery={searchQuery}
                        selectedFolder={selectedFolder}
                    />
                )}
            </div>
        </AppLayout>
    );
}
