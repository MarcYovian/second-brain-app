import { router } from '@inertiajs/react';
import {
    Database,
    FilePlus2,
    FileText,
    FolderTree,
    KeyRound,
    LayoutDashboard,
    ListTodo,
    Network,
    Plug,
    Search,
    Sparkles,
    X,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';

import { useCurrentVault, vaultPath } from '../lib/vaultRoutes';
import type { SearchHit, SearchMode, SearchResponse } from '../types';

interface CommandPaletteProps {
    open: boolean;
    onClose: () => void;
}

interface QuickAction {
    id: string;
    label: string;
    path: string;
    scoped: boolean;
    icon: 'dashboard' | 'notes' | 'create' | 'graph' | 'tasks' | 'integrations' | 'tokens' | 'vaults';
}

const QUICK_ACTION_DEFS: QuickAction[] = [
    { id: 'nav-dashboard', label: 'Go to Dashboard', path: '/dashboard', scoped: true, icon: 'dashboard' },
    { id: 'nav-notes', label: 'Browse All Notes', path: '/notes', scoped: true, icon: 'notes' },
    { id: 'nav-create', label: 'Create New Note', path: '/notes/create', scoped: true, icon: 'create' },
    { id: 'nav-graph', label: 'Open Knowledge Graph', path: '/graph', scoped: true, icon: 'graph' },
    { id: 'nav-tasks', label: 'Open Task Board', path: '/tasks', scoped: true, icon: 'tasks' },
    {
        id: 'nav-integrations',
        label: 'Integrations & MCP',
        path: '/integrations',
        scoped: true,
        icon: 'integrations',
    },
    { id: 'nav-tokens', label: 'Manage API Tokens', path: '/api-tokens', scoped: false, icon: 'tokens' },
    { id: 'nav-vaults', label: 'Manage Vaults', path: '/vaults', scoped: false, icon: 'vaults' },
];

const MODES: Array<{ value: SearchMode; label: string }> = [
    { value: 'hybrid', label: 'Hybrid' },
    { value: 'text', label: 'Text' },
    { value: 'semantic', label: 'Semantic' },
];

function QuickActionIcon({ kind }: { kind: QuickAction['icon'] }) {
    switch (kind) {
        case 'dashboard':
            return <LayoutDashboard className="h-4 w-4 text-violet-400" />;
        case 'notes':
            return <FolderTree className="h-4 w-4 text-violet-400" />;
        case 'create':
            return <FilePlus2 className="h-4 w-4 text-emerald-400" />;
        case 'graph':
            return <Network className="h-4 w-4 text-sky-400" />;
        case 'tasks':
            return <ListTodo className="h-4 w-4 text-amber-400" />;
        case 'integrations':
            return <Plug className="h-4 w-4 text-fuchsia-400" />;
        case 'tokens':
            return <KeyRound className="h-4 w-4 text-zinc-400" />;
        case 'vaults':
            return <Database className="h-4 w-4 text-violet-400" />;
    }
}

export default function CommandPalette({ open, onClose }: CommandPaletteProps) {
    const currentVault = useCurrentVault();
    const [query, setQuery] = useState('');
    const [mode, setMode] = useState<SearchMode>('hybrid');
    const [results, setResults] = useState<SearchHit[]>([]);
    const [loading, setLoading] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const [activeIndex, setActiveIndex] = useState(0);
    const inputRef = useRef<HTMLInputElement>(null);

    const trimmedQuery = query.trim();
    const isSearchActive = trimmedQuery.length > 0;

    const quickActions = useMemo(
        () =>
            QUICK_ACTION_DEFS.map((action) => {
                const href = action.scoped ? vaultPath(action.path, currentVault) : action.path;
                return {
                    ...action,
                    href,
                    hint: href,
                };
            }),
        [currentVault],
    );

    const selectableItems = useMemo(() => {
        if (isSearchActive) {
            return results.map((hit) => ({
                key: `${hit.note_id}-${hit.chunk_id}`,
                href: vaultPath(`/notes/${hit.note_id}`, currentVault),
            }));
        }
        return quickActions.map((action) => ({
            key: action.id,
            href: action.href,
        }));
    }, [isSearchActive, results, quickActions, currentVault]);

    useEffect(() => {
        if (!open) {
            return;
        }
        setActiveIndex(0);
        const timer = window.setTimeout(() => {
            inputRef.current?.focus();
            inputRef.current?.select();
        }, 10);
        return () => window.clearTimeout(timer);
    }, [open]);

    useEffect(() => {
        if (!open) {
            return;
        }
        if (!isSearchActive) {
            setResults([]);
            setError(null);
            setLoading(false);
            setActiveIndex(0);
            return;
        }

        const controller = new AbortController();
        setLoading(true);
        setError(null);

        const debounce = window.setTimeout(async () => {
            try {
                const params = new URLSearchParams({
                    q: trimmedQuery,
                    mode,
                    limit: '15',
                });
                const searchEndpoint = vaultPath('/search', currentVault);
                const response = await fetch(`${searchEndpoint}?${params.toString()}`, {
                    headers: { Accept: 'application/json' },
                    signal: controller.signal,
                });
                if (!response.ok) {
                    throw new Error(`Search failed (${response.status})`);
                }
                const payload = (await response.json()) as SearchResponse;
                setResults(payload.results ?? []);
                setActiveIndex(0);
            } catch (err) {
                if (err instanceof DOMException && err.name === 'AbortError') {
                    return;
                }
                setError('Unable to run search right now.');
                setResults([]);
            } finally {
                if (!controller.signal.aborted) {
                    setLoading(false);
                }
            }
        }, 180);

        return () => {
            window.clearTimeout(debounce);
            controller.abort();
        };
    }, [open, isSearchActive, trimmedQuery, mode, currentVault]);

    if (!open) {
        return null;
    }

    function navigateTo(href: string) {
        onClose();
        router.visit(href);
    }

    function handleKeyDown(event: React.KeyboardEvent<HTMLDivElement>) {
        if (event.key === 'Escape') {
            event.preventDefault();
            onClose();
            return;
        }
        if (selectableItems.length === 0) {
            return;
        }
        if (event.key === 'ArrowDown') {
            event.preventDefault();
            setActiveIndex((prev) => (prev + 1) % selectableItems.length);
        } else if (event.key === 'ArrowUp') {
            event.preventDefault();
            setActiveIndex((prev) => (prev - 1 + selectableItems.length) % selectableItems.length);
        } else if (event.key === 'Enter') {
            const target = selectableItems[activeIndex];
            if (target) {
                event.preventDefault();
                navigateTo(target.href);
            }
        }
    }

    return (
        <div
            className="fixed inset-0 z-50 flex items-start justify-center bg-black/70 px-4 pt-16 backdrop-blur-xs sm:pt-24"
            onClick={onClose}
            onKeyDown={handleKeyDown}
            role="dialog"
            aria-modal="true"
            aria-label="Command Palette"
        >
            <div
                className="w-full max-w-2xl overflow-hidden rounded-xl border border-zinc-200 bg-white shadow-2xl dark:border-zinc-800 dark:bg-zinc-900"
                onClick={(event) => event.stopPropagation()}
            >
                <div className="flex items-center gap-3 border-b border-zinc-200 px-4 py-3 dark:border-zinc-800">
                    <Search className="h-4 w-4 shrink-0 text-zinc-400" />
                    <input
                        ref={inputRef}
                        type="text"
                        value={query}
                        onChange={(event) => setQuery(event.target.value)}
                        placeholder="Search vault notes, headings, concepts, or jump to a page..."
                        className="w-full bg-transparent text-sm text-zinc-900 placeholder-zinc-400 outline-none dark:text-zinc-100 dark:placeholder-zinc-500"
                    />
                    {query && (
                        <button
                            type="button"
                            onClick={() => setQuery('')}
                            className="rounded p-1 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700 dark:hover:bg-zinc-800 dark:hover:text-zinc-200"
                            aria-label="Clear search"
                        >
                            <X className="h-3.5 w-3.5" />
                        </button>
                    )}
                    <button
                        type="button"
                        onClick={onClose}
                        className="rounded border border-zinc-200 px-1.5 py-0.5 text-[11px] font-medium text-zinc-500 dark:border-zinc-700 dark:text-zinc-400"
                    >
                        ESC
                    </button>
                </div>

                <div className="flex items-center justify-between border-b border-zinc-200 bg-zinc-50/70 px-4 py-2 dark:border-zinc-800 dark:bg-zinc-950/60">
                    <div className="flex items-center gap-1">
                        {MODES.map((item) => {
                            const selected = mode === item.value;
                            return (
                                <button
                                    key={item.value}
                                    type="button"
                                    onClick={() => setMode(item.value)}
                                    className={`inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs font-medium transition ${
                                        selected
                                            ? 'bg-violet-600 text-white'
                                            : 'text-zinc-600 hover:bg-zinc-200/70 dark:text-zinc-400 dark:hover:bg-zinc-800'
                                    }`}
                                >
                                    {item.value === 'hybrid' && <Sparkles className="h-3 w-3" />}
                                    <span>{item.label}</span>
                                </button>
                            );
                        })}
                    </div>
                    <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                        Arrow keys to select, Enter to open
                    </span>
                </div>

                <div className="max-h-96 overflow-y-auto p-2">
                    {!isSearchActive ? (
                        <div>
                            <div className="px-2.5 py-1.5 text-[11px] font-semibold tracking-wider text-zinc-400 uppercase dark:text-zinc-500">
                                Quick Navigation
                            </div>
                            <ul className="space-y-0.5">
                                {quickActions.map((action, index) => {
                                    const active = index === activeIndex;
                                    return (
                                        <li key={action.id}>
                                            <button
                                                type="button"
                                                onMouseEnter={() => setActiveIndex(index)}
                                                onClick={() => navigateTo(action.href)}
                                                className={`flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-sm transition ${
                                                    active
                                                        ? 'bg-violet-500/12 text-violet-700 dark:bg-violet-500/20 dark:text-violet-200'
                                                        : 'text-zinc-700 hover:bg-zinc-100 dark:text-zinc-300 dark:hover:bg-zinc-800/70'
                                                }`}
                                            >
                                                <span className="flex items-center gap-2.5 font-medium">
                                                    <QuickActionIcon kind={action.icon} />
                                                    <span>{action.label}</span>
                                                </span>
                                                <span className="font-mono text-xs text-zinc-400">{action.hint}</span>
                                            </button>
                                        </li>
                                    );
                                })}
                            </ul>
                        </div>
                    ) : loading ? (
                        <div className="px-4 py-8 text-center text-sm text-zinc-500 dark:text-zinc-400">
                            Searching vault ({mode})...
                        </div>
                    ) : error ? (
                        <div className="px-4 py-8 text-center text-sm text-rose-500">{error}</div>
                    ) : results.length === 0 ? (
                        <div className="px-4 py-8 text-center text-sm text-zinc-500 dark:text-zinc-400">
                            No matches found for &quot;{trimmedQuery}&quot;.
                        </div>
                    ) : (
                        <ul className="space-y-1">
                            {results.map((hit, index) => {
                                const active = index === activeIndex;
                                return (
                                    <li key={`${hit.note_id}-${hit.chunk_id}`}>
                                        <button
                                            type="button"
                                            onMouseEnter={() => setActiveIndex(index)}
                                            onClick={() => navigateTo(vaultPath(`/notes/${hit.note_id}`, currentVault))}
                                            className={`w-full rounded-lg px-3 py-2.5 text-left transition ${
                                                active
                                                    ? 'bg-violet-500/12 dark:bg-violet-500/20'
                                                    : 'hover:bg-zinc-100 dark:hover:bg-zinc-800/70'
                                            }`}
                                        >
                                            <div className="flex items-center justify-between gap-2">
                                                <span className="flex items-center gap-2 font-medium text-zinc-900 dark:text-zinc-100">
                                                    <FileText className="h-4 w-4 shrink-0 text-violet-400" />
                                                    <span className="truncate">{hit.title}</span>
                                                </span>
                                                <span className="shrink-0 rounded bg-zinc-200/80 px-1.5 py-0.5 font-mono text-[11px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400">
                                                    {hit.folder || 'root'}
                                                </span>
                                            </div>
                                            <div className="mt-0.5 truncate pl-6 font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                                                {hit.path}
                                                {hit.breadcrumb ? ` : ${hit.breadcrumb}` : ''}
                                            </div>
                                            {hit.snippet && (
                                                <p className="mt-1 line-clamp-2 pl-6 text-xs text-zinc-600 dark:text-zinc-400">
                                                    {hit.snippet}
                                                </p>
                                            )}
                                        </button>
                                    </li>
                                );
                            })}
                        </ul>
                    )}
                </div>
            </div>
        </div>
    );
}
