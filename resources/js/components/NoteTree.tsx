import { Link } from '@inertiajs/react';
import { ChevronDown, ChevronRight, FileText, Folder, FolderOpen, Search } from 'lucide-react';
import { useMemo, useState } from 'react';

import { useCurrentVault, vaultPath } from '../lib/vaultRoutes';
import type { NoteTreeItem } from '../types';

interface NoteTreeProps {
    notes: NoteTreeItem[];
    activeNoteId?: number;
    activeFolder?: string | null;
}

interface FolderNode {
    name: string;
    fullPath: string;
    children: Map<string, FolderNode>;
    notes: NoteTreeItem[];
    totalCount: number;
}

function buildTree(items: NoteTreeItem[]): FolderNode {
    const root: FolderNode = {
        name: 'vault',
        fullPath: '',
        children: new Map(),
        notes: [],
        totalCount: 0,
    };

    for (const item of items) {
        const cleanFolder = (item.folder || '').replace(/^\/+|\/+$/g, '');
        if (!cleanFolder) {
            root.notes.push(item);
            continue;
        }
        const parts = cleanFolder.split('/').filter(Boolean);
        let current = root;
        let pathAcc = '';
        for (const part of parts) {
            pathAcc = pathAcc ? `${pathAcc}/${part}` : part;
            let child = current.children.get(part);
            if (!child) {
                child = {
                    name: part,
                    fullPath: pathAcc,
                    children: new Map(),
                    notes: [],
                    totalCount: 0,
                };
                current.children.set(part, child);
            }
            current = child;
        }
        current.notes.push(item);
    }

    function tally(node: FolderNode): number {
        let count = node.notes.length;
        for (const child of node.children.values()) {
            count += tally(child);
        }
        node.totalCount = count;
        node.notes.sort((a, b) => a.title.localeCompare(b.title));
        return count;
    }

    tally(root);
    return root;
}

function collectAncestorFolders(path: string): string[] {
    const parts = path.split('/').filter(Boolean);
    if (parts.length <= 1) {
        return [];
    }
    const ancestors: string[] = [];
    let acc = '';
    for (let i = 0; i < parts.length - 1; i += 1) {
        acc = acc ? `${acc}/${parts[i]}` : parts[i];
        ancestors.push(acc);
    }
    return ancestors;
}

export default function NoteTree({ notes, activeNoteId, activeFolder }: NoteTreeProps) {
    const currentVault = useCurrentVault();
    const [filter, setFilter] = useState('');

    const defaultOpenFolders = useMemo(() => {
        const openSet = new Set<string>();
        if (activeNoteId !== undefined) {
            const active = notes.find((n) => n.id === activeNoteId);
            if (active) {
                for (const ancestor of collectAncestorFolders(active.path)) {
                    openSet.add(ancestor);
                }
            }
        }
        if (activeFolder) {
            const parts = activeFolder.split('/').filter(Boolean);
            let acc = '';
            for (const part of parts) {
                acc = acc ? `${acc}/${part}` : part;
                openSet.add(acc);
            }
        }
        return openSet;
    }, [notes, activeNoteId, activeFolder]);

    const [toggledFolders, setToggledFolders] = useState<Record<string, boolean>>({});

    const filteredNotes = useMemo(() => {
        const q = filter.trim().toLowerCase();
        if (!q) {
            return notes;
        }
        return notes.filter((n) => n.title.toLowerCase().includes(q) || n.path.toLowerCase().includes(q));
    }, [notes, filter]);

    const tree = useMemo(() => buildTree(filteredNotes), [filteredNotes]);
    const forceExpandAll = filter.trim().length > 0;

    function isExpanded(fullPath: string): boolean {
        if (forceExpandAll) {
            return true;
        }
        if (fullPath in toggledFolders) {
            return toggledFolders[fullPath];
        }
        if (defaultOpenFolders.has(fullPath)) {
            return true;
        }
        // Top-level folders start expanded if there are few notes
        return !fullPath.includes('/') && notes.length <= 40;
    }

    function toggleFolder(fullPath: string) {
        setToggledFolders((prev) => ({
            ...prev,
            [fullPath]: !isExpanded(fullPath),
        }));
    }

    function renderNode(node: FolderNode, depth: number) {
        const sortedChildren = Array.from(node.children.values()).sort((a, b) => a.name.localeCompare(b.name));

        return (
            <div className="space-y-0.5">
                {sortedChildren.map((child) => {
                    const expanded = isExpanded(child.fullPath);
                    return (
                        <div key={child.fullPath}>
                            <button
                                type="button"
                                onClick={() => toggleFolder(child.fullPath)}
                                style={{ paddingLeft: `${depth * 12 + 6}px` }}
                                className="flex w-full items-center justify-between rounded-md py-1 pr-2 text-left text-xs font-medium text-zinc-700 transition hover:bg-zinc-200/70 dark:text-zinc-300 dark:hover:bg-zinc-800/80"
                            >
                                <span className="flex min-w-0 items-center gap-1.5">
                                    {expanded ? (
                                        <ChevronDown className="h-3.5 w-3.5 shrink-0 text-zinc-400" />
                                    ) : (
                                        <ChevronRight className="h-3.5 w-3.5 shrink-0 text-zinc-400" />
                                    )}
                                    {expanded ? (
                                        <FolderOpen className="h-3.5 w-3.5 shrink-0 text-violet-400" />
                                    ) : (
                                        <Folder className="h-3.5 w-3.5 shrink-0 text-zinc-400" />
                                    )}
                                    <span className="truncate">{child.name}</span>
                                </span>
                                <span className="ml-2 shrink-0 rounded bg-zinc-200/70 px-1.5 py-0.2 text-[10px] text-zinc-500 dark:bg-zinc-800 dark:text-zinc-400">
                                    {child.totalCount}
                                </span>
                            </button>
                            {expanded && <div>{renderNode(child, depth + 1)}</div>}
                        </div>
                    );
                })}

                {node.notes.map((note) => {
                    const active = note.id === activeNoteId;
                    return (
                        <Link
                            key={note.id}
                            href={vaultPath(`/notes/${note.id}`, currentVault)}
                            style={{ paddingLeft: `${depth * 12 + 22}px` }}
                            className={`flex items-center gap-1.5 rounded-md py-1 pr-2 text-xs transition ${
                                active
                                    ? 'bg-violet-500/15 font-semibold text-violet-700 dark:bg-violet-500/20 dark:text-violet-200'
                                    : 'text-zinc-600 hover:bg-zinc-200/60 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-zinc-800/70 dark:hover:text-zinc-100'
                            }`}
                            title={note.path}
                        >
                            <FileText
                                className={`h-3.5 w-3.5 shrink-0 ${active ? 'text-violet-400' : 'text-zinc-400 dark:text-zinc-500'}`}
                            />
                            <span className="truncate">{note.title}</span>
                        </Link>
                    );
                })}
            </div>
        );
    }

    return (
        <div className="flex h-full flex-col">
            <div className="relative mb-2.5">
                <Search className="pointer-events-none absolute top-2.5 left-2.5 h-3.5 w-3.5 text-zinc-400" />
                <input
                    type="text"
                    value={filter}
                    onChange={(event) => setFilter(event.target.value)}
                    placeholder="Filter vault tree..."
                    className="w-full rounded-lg border border-zinc-200 bg-white py-1.5 pr-2.5 pl-8 text-xs text-zinc-900 placeholder-zinc-400 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100 dark:placeholder-zinc-500"
                />
            </div>

            <div className="flex-1 overflow-y-auto pr-1">
                {filteredNotes.length === 0 ? (
                    <p className="px-2 py-4 text-center text-xs text-zinc-500 dark:text-zinc-400">
                        No notes match filter.
                    </p>
                ) : (
                    renderNode(tree, 0)
                )}
            </div>
        </div>
    );
}
