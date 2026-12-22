import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { Archive, ArrowUpRight, Bell, Check, Copy, Database, Edit3, Plus, Save, Star, X } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { FormEvent } from 'react';

import AppLayout from '../../layouts/AppLayout';
import type { SharedProps, VaultSummary, VaultsIndexProps } from '../../types';

function CopyMcpButton({ path }: { path: string }) {
    const [copied, setCopied] = useState(false);

    async function handleCopy() {
        try {
            const fullUrl =
                typeof window !== 'undefined' && path.startsWith('/') ? `${window.location.origin}${path}` : path;
            await navigator.clipboard.writeText(fullUrl);
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1800);
        } catch {
            // Clipboard API may be unavailable on non-HTTPS origins
        }
    }

    return (
        <button
            type="button"
            onClick={handleCopy}
            className="inline-flex items-center gap-1 rounded border border-zinc-200 bg-zinc-50 px-2 py-0.5 text-[11px] font-medium text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-300 dark:hover:bg-zinc-800"
            title="Copy MCP URL"
        >
            {copied ? <Check className="h-3 w-3 text-emerald-500" /> : <Copy className="h-3 w-3" />}
            <span>{copied ? 'Copied' : 'Copy MCP URL'}</span>
        </button>
    );
}

function VaultRow({ vault, isOnlyActive }: { vault: VaultSummary; isOnlyActive: boolean }) {
    const [editing, setEditing] = useState(false);
    const [confirmArchive, setConfirmArchive] = useState(false);
    const [archiving, setArchiving] = useState(false);

    const { data, setData, put, processing, errors, reset } = useForm({
        name: vault.name,
        is_default: vault.is_default,
        notify_telegram: vault.notify_telegram,
        custom_host: vault.custom_host ?? '',
    });

    function openEdit() {
        setData({
            name: vault.name,
            is_default: vault.is_default,
            notify_telegram: vault.notify_telegram,
            custom_host: vault.custom_host ?? '',
        });
        setConfirmArchive(false);
        setEditing(true);
    }

    function cancelEdit() {
        reset();
        setEditing(false);
    }

    function handleSave(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        put(`/vaults/${vault.id}`, {
            preserveScroll: true,
            onSuccess: () => setEditing(false),
        });
    }

    function handleArchive() {
        setArchiving(true);
        router.delete(`/vaults/${vault.id}`, {
            preserveScroll: true,
            onFinish: () => {
                setArchiving(false);
                setConfirmArchive(false);
            },
        });
    }

    const mcpPath = `/api/v/${vault.slug}/mcp`;

    return (
        <div className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
            <div className="flex flex-wrap items-start justify-between gap-4">
                <div className="min-w-0 space-y-2">
                    <div className="flex flex-wrap items-center gap-2">
                        <Database className="h-4 w-4 shrink-0 text-violet-500 dark:text-violet-400" />
                        <h2 className="text-base font-semibold text-zinc-900 dark:text-zinc-100">{vault.name}</h2>
                        <span className="rounded bg-zinc-200/80 px-2 py-0.5 font-mono text-[11px] font-medium text-zinc-700 uppercase dark:bg-zinc-800 dark:text-zinc-300">
                            {vault.kind}
                        </span>
                        {vault.is_default && (
                            <span className="inline-flex items-center gap-1 rounded-full bg-amber-500/15 px-2 py-0.5 text-[11px] font-medium text-amber-700 dark:text-amber-300">
                                <Star className="h-3 w-3" />
                                <span>Default</span>
                            </span>
                        )}
                        {vault.notify_telegram && (
                            <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/15 px-2 py-0.5 text-[11px] font-medium text-sky-700 dark:text-sky-300">
                                <Bell className="h-3 w-3" />
                                <span>Telegram reminders</span>
                            </span>
                        )}
                    </div>

                    <div className="flex flex-wrap items-center gap-2 text-xs text-zinc-500 dark:text-zinc-400">
                        <span className="font-mono">slug: {vault.slug}</span>
                        <span>|</span>
                        <code className="rounded bg-zinc-100 px-1.5 py-0.5 font-mono text-[11px] text-zinc-700 dark:bg-zinc-950 dark:text-zinc-300">
                            {mcpPath}
                        </code>
                        <CopyMcpButton path={mcpPath} />
                    </div>
                    {vault.subdomain_mcp_url && (
                        <div className="flex flex-wrap items-center gap-2 text-xs text-zinc-500 dark:text-zinc-400">
                            <span className="text-[11px] font-medium text-violet-600 dark:text-violet-400">
                                Gemini / OAuth:
                            </span>
                            <code className="rounded bg-violet-500/10 px-1.5 py-0.5 font-mono text-[11px] text-violet-800 dark:text-violet-200">
                                {vault.subdomain_mcp_url}
                            </code>
                            <CopyMcpButton path={vault.subdomain_mcp_url} />
                        </div>
                    )}
                </div>

                <div className="flex flex-wrap items-center gap-2">
                    <Link
                        href={`/v/${vault.slug}/dashboard`}
                        className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-1.5 text-xs font-medium text-zinc-700 transition hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
                    >
                        <span>Open</span>
                        <ArrowUpRight className="h-3.5 w-3.5" />
                    </Link>

                    {!editing && (
                        <button
                            type="button"
                            onClick={openEdit}
                            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium text-zinc-700 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-800"
                        >
                            <Edit3 className="h-3.5 w-3.5" />
                            <span>Edit</span>
                        </button>
                    )}

                    {!confirmArchive ? (
                        <button
                            type="button"
                            disabled={isOnlyActive || vault.is_default}
                            onClick={() => {
                                setEditing(false);
                                setConfirmArchive(true);
                            }}
                            title={
                                vault.is_default
                                    ? 'Set another vault as default before archiving this vault.'
                                    : isOnlyActive
                                      ? 'At least one active vault is required.'
                                      : 'Archive vault'
                            }
                            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium text-rose-600 transition hover:bg-rose-500/10 disabled:cursor-not-allowed disabled:opacity-40 dark:border-zinc-800 dark:text-rose-400"
                        >
                            <Archive className="h-3.5 w-3.5" />
                            <span>Archive</span>
                        </button>
                    ) : (
                        <div className="inline-flex items-center gap-1.5 rounded-lg border border-rose-500/40 bg-rose-500/10 px-2.5 py-1">
                            <button
                                type="button"
                                disabled={archiving}
                                onClick={handleArchive}
                                className="rounded bg-rose-600 px-2 py-1 text-xs font-medium text-white hover:bg-rose-500 disabled:opacity-50"
                            >
                                {archiving ? 'Archiving...' : 'Confirm Archive'}
                            </button>
                            <button
                                type="button"
                                onClick={() => setConfirmArchive(false)}
                                className="px-2 py-1 text-xs text-zinc-600 hover:text-zinc-900 dark:text-zinc-300 dark:hover:text-white"
                            >
                                Cancel
                            </button>
                        </div>
                    )}
                </div>
            </div>

            {editing && (
                <form
                    onSubmit={handleSave}
                    className="mt-4 space-y-4 border-t border-zinc-200 pt-4 dark:border-zinc-800"
                >
                    <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                        <div>
                            <label
                                htmlFor={`vault-name-${vault.id}`}
                                className="mb-1 block text-xs font-medium text-zinc-600 dark:text-zinc-300"
                            >
                                Display Name
                            </label>
                            <input
                                id={`vault-name-${vault.id}`}
                                type="text"
                                required
                                maxLength={120}
                                value={data.name}
                                onChange={(event) => setData('name', event.target.value)}
                                className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                            {errors.name && <p className="mt-1 text-xs text-rose-500">{errors.name}</p>}
                        </div>

                        <div>
                            <label
                                htmlFor={`vault-host-${vault.id}`}
                                className="mb-1 block text-xs font-medium text-zinc-600 dark:text-zinc-300"
                            >
                                Custom MCP Hostname (optional)
                            </label>
                            <input
                                id={`vault-host-${vault.id}`}
                                type="text"
                                value={data.custom_host}
                                onChange={(event) => setData('custom_host', event.target.value)}
                                placeholder="Leave blank to use VAULT_HOST_SUFFIX"
                                className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 font-mono text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                            {errors.custom_host && <p className="mt-1 text-xs text-rose-500">{errors.custom_host}</p>}
                        </div>

                        <div className="flex flex-col justify-end gap-2.5 md:col-span-2">
                            <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-zinc-700 dark:text-zinc-300">
                                <input
                                    type="checkbox"
                                    checked={data.is_default}
                                    onChange={(event) => setData('is_default', event.target.checked)}
                                    className="rounded border-zinc-300 text-violet-600 focus:ring-violet-500 dark:border-zinc-700 dark:bg-zinc-900"
                                />
                                <span>Set as default vault</span>
                            </label>

                            <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-zinc-700 dark:text-zinc-300">
                                <input
                                    type="checkbox"
                                    checked={data.notify_telegram}
                                    onChange={(event) => setData('notify_telegram', event.target.checked)}
                                    className="rounded border-zinc-300 text-violet-600 focus:ring-violet-500 dark:border-zinc-700 dark:bg-zinc-900"
                                />
                                <span>Enable Telegram daily reminders</span>
                            </label>
                        </div>
                    </div>

                    <div className="flex items-center justify-end gap-2">
                        <button
                            type="button"
                            onClick={cancelEdit}
                            className="inline-flex items-center gap-1 rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-800"
                        >
                            <X className="h-3.5 w-3.5" />
                            <span>Cancel</span>
                        </button>
                        <button
                            type="submit"
                            disabled={processing || !data.name.trim()}
                            className="inline-flex items-center gap-1.5 rounded-lg bg-violet-600 px-3.5 py-1.5 text-xs font-medium text-white transition hover:bg-violet-500 disabled:opacity-50"
                        >
                            <Save className="h-3.5 w-3.5" />
                            <span>{processing ? 'Saving...' : 'Save Changes'}</span>
                        </button>
                    </div>
                </form>
            )}
        </div>
    );
}

export default function VaultsIndex({ vaults: vaultsProp, archived_vaults: archivedProp }: VaultsIndexProps) {
    const page = usePage<SharedProps>();
    const combined = vaultsProp ?? page.props.vaults ?? [];

    const { activeVaults, archivedVaults } = useMemo(() => {
        const active: VaultSummary[] = [];
        const archivedMap = new Map<number, VaultSummary>();
        for (const v of combined) {
            if (v.archived_at) {
                archivedMap.set(v.id, v);
            } else {
                active.push(v);
            }
        }
        for (const v of archivedProp ?? []) {
            archivedMap.set(v.id, v);
        }
        return {
            activeVaults: active,
            archivedVaults: Array.from(archivedMap.values()),
        };
    }, [combined, archivedProp]);

    return (
        <AppLayout>
            <Head title="Manage Vaults" />

            <div className="mx-auto max-w-5xl space-y-6">
                <header className="flex flex-wrap items-center justify-between gap-4">
                    <div>
                        <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                            Vaults
                        </h1>
                        <p className="mt-0.5 text-sm text-zinc-500 dark:text-zinc-400">
                            Manage isolated Markdown vaults, default routing, Telegram digests, and MCP endpoints.
                        </p>
                    </div>

                    <Link
                        href="/vaults/create"
                        className="inline-flex items-center gap-2 rounded-lg bg-violet-600 px-3.5 py-2 text-sm font-medium text-white transition hover:bg-violet-500"
                    >
                        <Plus className="h-4 w-4" />
                        <span>New Vault</span>
                    </Link>
                </header>

                {activeVaults.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-zinc-300 px-6 py-12 text-center dark:border-zinc-800">
                        <p className="text-sm text-zinc-500 dark:text-zinc-400">
                            No active vaults found. Create your first vault to get started.
                        </p>
                    </div>
                ) : (
                    <div className="space-y-4">
                        {activeVaults.map((vault) => (
                            <VaultRow key={vault.id} vault={vault} isOnlyActive={activeVaults.length <= 1} />
                        ))}
                    </div>
                )}

                {archivedVaults.length > 0 && (
                    <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/50">
                        <h2 className="mb-3 flex items-center gap-2 text-sm font-semibold text-zinc-700 dark:text-zinc-300">
                            <Archive className="h-4 w-4 text-zinc-400" />
                            <span>Archived Vaults ({archivedVaults.length})</span>
                        </h2>
                        <p className="mb-3 text-xs text-zinc-500 dark:text-zinc-400">
                            Archived vaults remain on disk and in the database, but web routes and API tokens cannot
                            access them.
                        </p>
                        <div className="divide-y divide-zinc-100 dark:divide-zinc-800/80">
                            {archivedVaults.map((vault) => (
                                <div
                                    key={vault.id}
                                    className="flex flex-wrap items-center justify-between gap-3 py-2.5 text-xs first:pt-0 last:pb-0"
                                >
                                    <div className="flex flex-wrap items-center gap-2">
                                        <span className="font-semibold text-zinc-700 dark:text-zinc-300">
                                            {vault.name}
                                        </span>
                                        <span className="font-mono text-zinc-500 dark:text-zinc-400">
                                            ({vault.slug})
                                        </span>
                                        <span className="rounded bg-zinc-200/70 px-1.5 py-0.5 font-mono text-[10px] text-zinc-600 uppercase dark:bg-zinc-800 dark:text-zinc-400">
                                            {vault.kind}
                                        </span>
                                    </div>
                                    <span className="font-mono text-[11px] text-zinc-400">
                                        Archived: {vault.archived_at ? vault.archived_at.slice(0, 10) : 'yes'}
                                    </span>
                                </div>
                            ))}
                        </div>
                    </section>
                )}
            </div>
        </AppLayout>
    );
}
