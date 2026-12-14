import { Link, router, usePage } from '@inertiajs/react';
import {
    Bot,
    BrainCircuit,
    Check,
    CheckCircle2,
    ChevronDown,
    Database,
    FileText,
    GitBranch,
    KeyRound,
    LayoutDashboard,
    ListTodo,
    LogOut,
    Menu,
    Moon,
    Network,
    Plug,
    RefreshCw,
    Search,
    Settings2,
    Sun,
    X,
} from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import type { ReactNode } from 'react';

import CommandPalette from '../components/CommandPalette';
import { stripVaultPrefix, vaultPath } from '../lib/vaultRoutes';
import type { SharedProps, VaultSummary } from '../types';

interface AppLayoutProps {
    children: ReactNode;
}

interface NavItem {
    label: string;
    path: string;
    scoped: boolean;
    match: (rawUrl: string, routePath: string) => boolean;
    icon: typeof LayoutDashboard;
}

const NAV_ITEMS: NavItem[] = [
    {
        label: 'Dashboard',
        path: '/dashboard',
        scoped: true,
        match: (rawUrl, routePath) =>
            !rawUrl.startsWith('/vaults') &&
            !rawUrl.startsWith('/api-tokens') &&
            (routePath === '/' || routePath === '' || routePath === '/dashboard'),
        icon: LayoutDashboard,
    },
    {
        label: 'Notes',
        path: '/notes',
        scoped: true,
        match: (_rawUrl, routePath) => routePath.startsWith('/notes'),
        icon: FileText,
    },
    {
        label: 'Graph',
        path: '/graph',
        scoped: true,
        match: (_rawUrl, routePath) => routePath.startsWith('/graph'),
        icon: Network,
    },
    {
        label: 'Tasks',
        path: '/tasks',
        scoped: true,
        match: (_rawUrl, routePath) => routePath.startsWith('/tasks'),
        icon: ListTodo,
    },
    {
        label: 'Automations',
        path: '/automations',
        scoped: true,
        match: (_rawUrl, routePath) => routePath.startsWith('/automations'),
        icon: Bot,
    },
    {
        label: 'Integrations',
        path: '/integrations',
        scoped: true,
        match: (_rawUrl, routePath) => routePath.startsWith('/integrations'),
        icon: Plug,
    },
    {
        label: 'API Tokens',
        path: '/api-tokens',
        scoped: false,
        match: (rawUrl) => rawUrl.startsWith('/api-tokens'),
        icon: KeyRound,
    },
];

function VaultKindBadge({ kind }: { kind: string }) {
    return (
        <span className="rounded bg-zinc-200/80 px-1.5 py-0.5 font-mono text-[10px] font-medium text-zinc-600 uppercase dark:bg-zinc-800 dark:text-zinc-400">
            {kind}
        </span>
    );
}

export default function AppLayout({ children }: AppLayoutProps) {
    const page = usePage<SharedProps>();
    const currentUrl = page.url.split('?')[0] ?? '/';
    const routePath = stripVaultPrefix(currentUrl);
    const user = page.props.auth?.user;
    const vaults: VaultSummary[] = page.props.vaults ?? [];
    const currentVault: VaultSummary | null = page.props.currentVault ?? null;
    const rawToast = page.flash?.toast;
    const toastMessage = typeof rawToast === 'string' ? rawToast : null;

    const [paletteOpen, setPaletteOpen] = useState(false);
    const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
    const [switcherOpen, setSwitcherOpen] = useState(false);
    const [dismissedToast, setDismissedToast] = useState<string | null>(null);
    const [actionBusy, setActionBusy] = useState<'sync' | 'rebuild' | null>(null);
    const [isDark, setIsDark] = useState(true);
    const switcherRef = useRef<HTMLDivElement>(null);

    useEffect(() => {
        if (typeof document !== 'undefined') {
            setIsDark(document.documentElement.classList.contains('dark'));
        }
    }, []);

    useEffect(() => {
        if (toastMessage) {
            setDismissedToast(null);
            const timer = window.setTimeout(() => {
                setDismissedToast(toastMessage);
            }, 6000);
            return () => window.clearTimeout(timer);
        }
        return undefined;
    }, [toastMessage]);

    useEffect(() => {
        function handleGlobalKeyDown(event: KeyboardEvent) {
            if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
                event.preventDefault();
                setPaletteOpen((prev) => !prev);
            } else if (event.key === 'Escape') {
                setSwitcherOpen(false);
            }
        }
        window.addEventListener('keydown', handleGlobalKeyDown);
        return () => window.removeEventListener('keydown', handleGlobalKeyDown);
    }, []);

    useEffect(() => {
        if (!switcherOpen) {
            return;
        }
        function handleOutsideClick(event: MouseEvent) {
            if (switcherRef.current && !switcherRef.current.contains(event.target as Node)) {
                setSwitcherOpen(false);
            }
        }
        document.addEventListener('mousedown', handleOutsideClick);
        return () => document.removeEventListener('mousedown', handleOutsideClick);
    }, [switcherOpen]);

    function toggleTheme() {
        const nextDark = !isDark;
        setIsDark(nextDark);
        document.documentElement.classList.toggle('dark', nextDark);
        try {
            localStorage.setItem('sb-theme', nextDark ? 'dark' : 'light');
            const meta = document.querySelector('meta[name="theme-color"]');
            if (meta) {
                meta.setAttribute('content', nextDark ? '#09090b' : '#fafafa');
            }
        } catch {
            // Ignore storage unavailability
        }
    }

    function runQuickAction(kind: 'sync' | 'rebuild') {
        const basePath = kind === 'sync' ? '/vault-syncs' : '/index-rebuilds';
        const endpoint = vaultPath(basePath, currentVault);
        setActionBusy(kind);
        router.post(
            endpoint,
            {},
            {
                preserveScroll: true,
                onFinish: () => setActionBusy(null),
            },
        );
    }

    function handleLogout() {
        router.delete('/logout');
    }

    const homeHref = vaultPath('/dashboard', currentVault);

    const sidebarContent = (
        <div className="flex h-full flex-col justify-between bg-zinc-100/80 p-3 dark:bg-zinc-950">
            <div className="space-y-3.5">
                <div className="flex items-center justify-between px-2 pt-1">
                    <Link
                        href={homeHref}
                        className="flex items-center gap-2.5"
                        onClick={() => setMobileMenuOpen(false)}
                    >
                        <div className="flex h-8 w-8 items-center justify-center rounded-lg bg-violet-600 text-white shadow-xs">
                            <BrainCircuit className="h-4.5 w-4.5" />
                        </div>
                        <div>
                            <div className="text-sm font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                                {page.props.name || 'Second Brain'}
                            </div>
                            <div className="text-[10px] font-medium tracking-wider text-zinc-500 uppercase">
                                Vault Workspace
                            </div>
                        </div>
                    </Link>
                    <button
                        type="button"
                        onClick={toggleTheme}
                        className="rounded-lg border border-zinc-200 p-1.5 text-zinc-600 hover:bg-zinc-200/70 dark:border-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-900"
                        title={isDark ? 'Switch to light theme' : 'Switch to dark theme'}
                        aria-label="Toggle theme"
                    >
                        {isDark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
                    </button>
                </div>

                <div ref={switcherRef} className="relative">
                    <button
                        type="button"
                        onClick={() => setSwitcherOpen((prev) => !prev)}
                        aria-expanded={switcherOpen}
                        aria-haspopup="menu"
                        className="flex w-full items-center justify-between gap-2 rounded-lg border border-zinc-200 bg-white px-2.5 py-2 text-left text-xs shadow-2xs transition hover:border-violet-500/50 dark:border-zinc-800 dark:bg-zinc-900"
                    >
                        <span className="flex min-w-0 items-center gap-2">
                            <Database className="h-3.5 w-3.5 shrink-0 text-violet-500 dark:text-violet-400" />
                            <span className="min-w-0">
                                <span className="block truncate font-semibold text-zinc-900 dark:text-zinc-100">
                                    {currentVault ? currentVault.name : 'Select Vault'}
                                </span>
                                <span className="block truncate font-mono text-[10px] text-zinc-500 dark:text-zinc-400">
                                    {currentVault ? `${currentVault.slug} (${currentVault.kind})` : 'Global view'}
                                </span>
                            </span>
                        </span>
                        <ChevronDown
                            className={`h-3.5 w-3.5 shrink-0 text-zinc-400 transition-transform ${
                                switcherOpen ? 'rotate-180' : ''
                            }`}
                        />
                    </button>

                    {switcherOpen && (
                        <div
                            role="menu"
                            className="absolute right-0 left-0 z-30 mt-1.5 overflow-hidden rounded-xl border border-zinc-200 bg-white shadow-lg dark:border-zinc-800 dark:bg-zinc-900"
                        >
                            <div className="px-2.5 py-1.5 text-[10px] font-semibold tracking-wider text-zinc-400 uppercase dark:text-zinc-500">
                                Vaults
                            </div>
                            <div className="max-h-56 space-y-0.5 overflow-y-auto px-1.5 pb-1.5">
                                {vaults.length === 0 ? (
                                    <div className="px-2 py-2 text-xs text-zinc-500 dark:text-zinc-400">
                                        No active vaults
                                    </div>
                                ) : (
                                    vaults.map((v) => {
                                        const isActive = currentVault?.slug === v.slug;
                                        return (
                                            <Link
                                                key={v.id}
                                                href={`/v/${v.slug}/dashboard`}
                                                role="menuitem"
                                                onClick={() => {
                                                    setSwitcherOpen(false);
                                                    setMobileMenuOpen(false);
                                                }}
                                                className={`flex items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-xs transition ${
                                                    isActive
                                                        ? 'bg-violet-600/12 text-violet-700 dark:bg-violet-500/20 dark:text-violet-200'
                                                        : 'text-zinc-700 hover:bg-zinc-100 dark:text-zinc-300 dark:hover:bg-zinc-800'
                                                }`}
                                            >
                                                <span className="min-w-0 flex-1">
                                                    <span className="flex items-center gap-1.5">
                                                        <span className="truncate font-medium">{v.name}</span>
                                                        <VaultKindBadge kind={v.kind} />
                                                    </span>
                                                    <span className="block truncate font-mono text-[10px] text-zinc-500 dark:text-zinc-400">
                                                        /v/{v.slug}
                                                    </span>
                                                </span>
                                                {isActive && (
                                                    <Check className="h-3.5 w-3.5 shrink-0 text-violet-500 dark:text-violet-400" />
                                                )}
                                            </Link>
                                        );
                                    })
                                )}
                            </div>
                            <div className="border-t border-zinc-200 p-1.5 dark:border-zinc-800">
                                <Link
                                    href="/vaults"
                                    role="menuitem"
                                    onClick={() => {
                                        setSwitcherOpen(false);
                                        setMobileMenuOpen(false);
                                    }}
                                    className="flex items-center gap-2 rounded-lg px-2 py-1.5 text-xs font-medium text-zinc-700 transition hover:bg-zinc-100 hover:text-zinc-900 dark:text-zinc-300 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
                                >
                                    <Settings2 className="h-3.5 w-3.5 text-zinc-400" />
                                    <span>Manage Vaults</span>
                                </Link>
                            </div>
                        </div>
                    )}
                </div>

                <button
                    type="button"
                    onClick={() => {
                        setMobileMenuOpen(false);
                        setPaletteOpen(true);
                    }}
                    className="flex w-full items-center justify-between rounded-lg border border-zinc-200 bg-white px-3 py-2 text-xs text-zinc-500 shadow-2xs transition hover:border-violet-500/50 hover:text-zinc-900 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400 dark:hover:text-zinc-100"
                >
                    <span className="flex items-center gap-2">
                        <Search className="h-3.5 w-3.5" />
                        <span>Search vault...</span>
                    </span>
                    <kbd className="rounded border border-zinc-200 px-1.5 py-0.5 font-mono text-[10px] dark:border-zinc-700">
                        Ctrl+K
                    </kbd>
                </button>

                <nav className="space-y-1" aria-label="Primary Navigation">
                    {NAV_ITEMS.map((item) => {
                        const Icon = item.icon;
                        const href = item.scoped ? vaultPath(item.path, currentVault) : item.path;
                        const active = item.match(currentUrl, routePath);
                        return (
                            <Link
                                key={item.path}
                                href={href}
                                onClick={() => setMobileMenuOpen(false)}
                                className={`flex items-center gap-2.5 rounded-lg px-3 py-2 text-sm font-medium transition ${
                                    active
                                        ? 'bg-violet-600/12 text-violet-700 dark:bg-violet-500/18 dark:text-violet-200'
                                        : 'text-zinc-600 hover:bg-zinc-200/70 hover:text-zinc-900 dark:text-zinc-400 dark:hover:bg-zinc-900 dark:hover:text-zinc-100'
                                }`}
                            >
                                <Icon className={`h-4 w-4 ${active ? 'text-violet-500 dark:text-violet-400' : ''}`} />
                                <span>{item.label}</span>
                            </Link>
                        );
                    })}
                </nav>

                {currentVault && (
                    <div className="border-t border-zinc-200 pt-3 dark:border-zinc-800/80">
                        <div className="mb-2 px-2 text-[10px] font-semibold tracking-wider text-zinc-400 uppercase dark:text-zinc-500">
                            Vault Actions
                        </div>
                        <div className="space-y-1">
                            <button
                                type="button"
                                disabled={actionBusy !== null}
                                onClick={() => runQuickAction('sync')}
                                className="flex w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left text-xs font-medium text-zinc-600 transition hover:bg-zinc-200/70 hover:text-zinc-900 disabled:opacity-50 dark:text-zinc-400 dark:hover:bg-zinc-900 dark:hover:text-zinc-100"
                            >
                                <GitBranch className={`h-3.5 w-3.5 ${actionBusy === 'sync' ? 'animate-pulse' : ''}`} />
                                <span>{actionBusy === 'sync' ? 'Syncing Vault...' : 'Sync Vault'}</span>
                            </button>
                            <button
                                type="button"
                                disabled={actionBusy !== null}
                                onClick={() => runQuickAction('rebuild')}
                                className="flex w-full items-center gap-2 rounded-lg px-3 py-1.5 text-left text-xs font-medium text-zinc-600 transition hover:bg-zinc-200/70 hover:text-zinc-900 disabled:opacity-50 dark:text-zinc-400 dark:hover:bg-zinc-900 dark:hover:text-zinc-100"
                            >
                                <RefreshCw
                                    className={`h-3.5 w-3.5 ${actionBusy === 'rebuild' ? 'animate-spin' : ''}`}
                                />
                                <span>{actionBusy === 'rebuild' ? 'Rebuilding...' : 'Rebuild Index'}</span>
                            </button>
                        </div>
                    </div>
                )}
            </div>

            {user && (
                <div className="border-t border-zinc-200 pt-3 dark:border-zinc-800">
                    <div className="flex items-center justify-between gap-2 rounded-lg px-2 py-1.5">
                        <div className="min-w-0">
                            <div className="truncate text-xs font-semibold text-zinc-900 dark:text-zinc-100">
                                {user.name}
                            </div>
                            <div className="truncate text-[11px] text-zinc-500 dark:text-zinc-400">{user.email}</div>
                        </div>
                        <button
                            type="button"
                            onClick={handleLogout}
                            className="rounded-lg p-1.5 text-zinc-500 transition hover:bg-zinc-200 hover:text-rose-600 dark:text-zinc-400 dark:hover:bg-zinc-900 dark:hover:text-rose-400"
                            title="Sign out"
                            aria-label="Sign out"
                        >
                            <LogOut className="h-4 w-4" />
                        </button>
                    </div>
                </div>
            )}
        </div>
    );

    return (
        <div className="flex min-h-screen bg-zinc-50 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
            <aside className="hidden w-64 shrink-0 border-r border-zinc-200 md:block dark:border-zinc-800/80">
                <div className="sticky top-0 h-screen">{sidebarContent}</div>
            </aside>

            {mobileMenuOpen && (
                <div className="fixed inset-0 z-40 flex md:hidden">
                    <div className="fixed inset-0 bg-black/60" onClick={() => setMobileMenuOpen(false)} />
                    <div className="relative z-10 w-72 max-w-[85vw] border-r border-zinc-200 bg-zinc-100 dark:border-zinc-800 dark:bg-zinc-950">
                        <button
                            type="button"
                            onClick={() => setMobileMenuOpen(false)}
                            className="absolute top-3 right-3 rounded-lg p-1 text-zinc-500 hover:bg-zinc-200 dark:text-zinc-400 dark:hover:bg-zinc-900"
                            aria-label="Close navigation"
                        >
                            <X className="h-4 w-4" />
                        </button>
                        {sidebarContent}
                    </div>
                </div>
            )}

            <div className="flex min-w-0 flex-1 flex-col">
                <header className="sticky top-0 z-30 flex items-center justify-between border-b border-zinc-200 bg-zinc-50/90 px-4 py-2.5 backdrop-blur-sm md:hidden dark:border-zinc-800 dark:bg-zinc-950/90">
                    <div className="flex items-center gap-2.5">
                        <button
                            type="button"
                            onClick={() => setMobileMenuOpen(true)}
                            className="rounded-lg border border-zinc-200 p-1.5 text-zinc-700 dark:border-zinc-800 dark:text-zinc-300"
                            aria-label="Open navigation"
                        >
                            <Menu className="h-4 w-4" />
                        </button>
                        <Link href={homeHref} className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                            {currentVault ? currentVault.name : 'Second Brain'}
                        </Link>
                    </div>
                    <div className="flex items-center gap-2">
                        <button
                            type="button"
                            onClick={() => setPaletteOpen(true)}
                            className="rounded-lg border border-zinc-200 p-1.5 text-zinc-600 dark:border-zinc-800 dark:text-zinc-300"
                            aria-label="Open search"
                        >
                            <Search className="h-4 w-4" />
                        </button>
                        <button
                            type="button"
                            onClick={toggleTheme}
                            className="rounded-lg border border-zinc-200 p-1.5 text-zinc-600 dark:border-zinc-800 dark:text-zinc-300"
                            aria-label="Toggle theme"
                        >
                            {isDark ? <Sun className="h-4 w-4" /> : <Moon className="h-4 w-4" />}
                        </button>
                    </div>
                </header>

                <main className="flex-1 p-4 sm:p-6 lg:p-8">{children}</main>
            </div>

            {toastMessage && dismissedToast !== toastMessage && (
                <div
                    role="status"
                    className="fixed right-4 bottom-4 z-50 flex max-w-md items-center gap-3 rounded-xl border border-emerald-500/30 bg-white px-4 py-3 text-sm text-zinc-900 shadow-xl dark:bg-zinc-900 dark:text-zinc-100"
                >
                    <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-500" />
                    <span className="flex-1">{toastMessage}</span>
                    <button
                        type="button"
                        onClick={() => setDismissedToast(toastMessage)}
                        className="rounded p-1 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700 dark:hover:bg-zinc-800 dark:hover:text-zinc-200"
                        aria-label="Dismiss notification"
                    >
                        <X className="h-3.5 w-3.5" />
                    </button>
                </div>
            )}

            <CommandPalette open={paletteOpen} onClose={() => setPaletteOpen(false)} />
        </div>
    );
}
