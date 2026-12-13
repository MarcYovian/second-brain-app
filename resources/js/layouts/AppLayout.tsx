import { Link, router, usePage } from '@inertiajs/react';
import {
    Bot,
    BrainCircuit,
    CheckCircle2,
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
    Sun,
    X,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import type { ReactNode } from 'react';

import CommandPalette from '../components/CommandPalette';
import type { SharedProps } from '../types';

interface AppLayoutProps {
    children: ReactNode;
}

const NAV_ITEMS = [
    { label: 'Dashboard', href: '/', match: (url: string) => url === '/' || url === '', icon: LayoutDashboard },
    { label: 'Notes', href: '/notes', match: (url: string) => url.startsWith('/notes'), icon: FileText },
    { label: 'Graph', href: '/graph', match: (url: string) => url.startsWith('/graph'), icon: Network },
    { label: 'Tasks', href: '/tasks', match: (url: string) => url.startsWith('/tasks'), icon: ListTodo },
    {
        label: 'Automations',
        href: '/automations',
        match: (url: string) => url.startsWith('/automations'),
        icon: Bot,
    },
    {
        label: 'Integrations',
        href: '/integrations',
        match: (url: string) => url.startsWith('/integrations'),
        icon: Plug,
    },
    { label: 'API Tokens', href: '/api-tokens', match: (url: string) => url.startsWith('/api-tokens'), icon: KeyRound },
];

export default function AppLayout({ children }: AppLayoutProps) {
    const page = usePage<SharedProps>();
    const currentUrl = page.url.split('?')[0] ?? '/';
    const user = page.props.auth?.user;
    const rawToast = page.flash?.toast;
    const toastMessage = typeof rawToast === 'string' ? rawToast : null;

    const [paletteOpen, setPaletteOpen] = useState(false);
    const [mobileMenuOpen, setMobileMenuOpen] = useState(false);
    const [dismissedToast, setDismissedToast] = useState<string | null>(null);
    const [actionBusy, setActionBusy] = useState<'sync' | 'rebuild' | null>(null);
    const [isDark, setIsDark] = useState(true);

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
            }
        }
        window.addEventListener('keydown', handleGlobalKeyDown);
        return () => window.removeEventListener('keydown', handleGlobalKeyDown);
    }, []);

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
        const endpoint = kind === 'sync' ? '/vault-syncs' : '/index-rebuilds';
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

    const sidebarContent = (
        <div className="flex h-full flex-col justify-between bg-zinc-100/80 p-3 dark:bg-zinc-950">
            <div className="space-y-4">
                <div className="flex items-center justify-between px-2 pt-1">
                    <Link href="/" className="flex items-center gap-2.5" onClick={() => setMobileMenuOpen(false)}>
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
                        const active = item.match(currentUrl);
                        return (
                            <Link
                                key={item.href}
                                href={item.href}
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
                            <RefreshCw className={`h-3.5 w-3.5 ${actionBusy === 'rebuild' ? 'animate-spin' : ''}`} />
                            <span>{actionBusy === 'rebuild' ? 'Rebuilding...' : 'Rebuild Index'}</span>
                        </button>
                    </div>
                </div>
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
                        <Link href="/" className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                            Second Brain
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
