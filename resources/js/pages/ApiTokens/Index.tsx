import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import { AlertTriangle, Check, Copy, Database, KeyRound, Plus, Shield, Trash2, X } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { FormEvent } from 'react';

import AppLayout from '../../layouts/AppLayout';
import type { ApiTokensIndexProps, SharedProps, VaultSummary } from '../../types';

export default function ApiTokensIndex({ tokens, available_abilities, vaults: vaultsProp }: ApiTokensIndexProps) {
    const page = usePage<SharedProps>();
    const rawCreatedToken = page.flash?.created_token;
    const createdToken = typeof rawCreatedToken === 'string' ? rawCreatedToken : null;

    const availableVaults: VaultSummary[] = useMemo(
        () => (vaultsProp ?? page.props.vaults ?? []).filter((v) => !v.archived_at),
        [vaultsProp, page.props.vaults],
    );

    const [bannerDismissed, setBannerDismissed] = useState(false);
    const [copied, setCopied] = useState(false);
    const [revokingId, setRevokingId] = useState<number | null>(null);

    const { data, setData, post, processing, errors, reset } = useForm<{
        name: string;
        abilities: string[];
        vault_ids: number[];
    }>({
        name: '',
        abilities: available_abilities.includes('mcp') ? ['mcp'] : [],
        vault_ids: [],
    });

    useEffect(() => {
        if (createdToken) {
            setBannerDismissed(false);
            setCopied(false);
        }
    }, [createdToken]);

    function toggleAbility(ability: string) {
        if (data.abilities.includes(ability)) {
            setData(
                'abilities',
                data.abilities.filter((item) => item !== ability),
            );
        } else {
            setData('abilities', [...data.abilities, ability]);
        }
    }

    function toggleVault(vaultId: number) {
        if (data.vault_ids.includes(vaultId)) {
            setData(
                'vault_ids',
                data.vault_ids.filter((id) => id !== vaultId),
            );
        } else {
            setData('vault_ids', [...data.vault_ids, vaultId]);
        }
    }

    function handleCreate(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        post('/api-tokens', {
            preserveScroll: true,
            onSuccess: () => {
                reset('name');
            },
        });
    }

    async function handleCopyToken(token: string) {
        try {
            await navigator.clipboard.writeText(token);
            setCopied(true);
            window.setTimeout(() => setCopied(false), 2000);
        } catch {
            // Clipboard API may be unavailable on non-HTTPS origins
        }
    }

    function handleRevoke(tokenId: number) {
        setRevokingId(tokenId);
        router.delete(`/api-tokens/${tokenId}`, {
            preserveScroll: true,
            onFinish: () => setRevokingId(null),
        });
    }

    return (
        <AppLayout>
            <Head title="API Tokens" />

            <div className="mx-auto max-w-5xl space-y-6">
                <header>
                    <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                        API Tokens
                    </h1>
                    <p className="mt-0.5 text-sm text-zinc-500 dark:text-zinc-400">
                        Create scoped Bearer tokens for MCP clients, HTTP capture scripts, and browser clippers.
                    </p>
                </header>

                {createdToken && !bannerDismissed && (
                    <div
                        role="alert"
                        className="rounded-xl border border-amber-500/40 bg-amber-500/10 p-4 text-sm text-amber-950 dark:text-amber-100"
                    >
                        <div className="flex items-start justify-between gap-3">
                            <div className="flex items-start gap-2.5">
                                <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-500" />
                                <div>
                                    <h2 className="font-semibold">Copy your new API token now</h2>
                                    <p className="mt-0.5 text-xs text-amber-800 dark:text-amber-200">
                                        For security, this plain token is only shown once and cannot be retrieved after
                                        you leave this page.
                                    </p>
                                </div>
                            </div>
                            <button
                                type="button"
                                onClick={() => setBannerDismissed(true)}
                                className="rounded p-1 text-amber-700 hover:bg-amber-500/20 dark:text-amber-300"
                                aria-label="Dismiss token banner"
                            >
                                <X className="h-4 w-4" />
                            </button>
                        </div>

                        <div className="mt-3 flex flex-wrap items-center gap-2">
                            <code className="flex-1 overflow-x-auto rounded-lg border border-amber-500/30 bg-white px-3 py-2 font-mono text-xs text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
                                {createdToken}
                            </code>
                            <button
                                type="button"
                                onClick={() => handleCopyToken(createdToken)}
                                className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-2 text-xs font-medium text-white hover:bg-amber-500"
                            >
                                {copied ? <Check className="h-3.5 w-3.5" /> : <Copy className="h-3.5 w-3.5" />}
                                <span>{copied ? 'Copied' : 'Copy Token'}</span>
                            </button>
                        </div>
                    </div>
                )}

                <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                    <h2 className="mb-4 flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                        <Plus className="h-4 w-4 text-violet-400" />
                        <span>Create New Token</span>
                    </h2>

                    <form onSubmit={handleCreate} className="space-y-4">
                        <div>
                            <label
                                htmlFor="token-name"
                                className="mb-1 block text-xs font-medium text-zinc-600 dark:text-zinc-300"
                            >
                                Token Name
                            </label>
                            <input
                                id="token-name"
                                type="text"
                                required
                                value={data.name}
                                onChange={(event) => setData('name', event.target.value)}
                                placeholder="e.g. Claude Desktop or Mobile Clipper"
                                className="w-full max-w-md rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                            {errors.name && <p className="mt-1 text-xs text-rose-500">{errors.name}</p>}
                        </div>

                        <div>
                            <span className="mb-2 block text-xs font-medium text-zinc-600 dark:text-zinc-300">
                                Abilities
                            </span>
                            <div className="flex flex-wrap gap-3">
                                {available_abilities.map((ability) => {
                                    const checked = data.abilities.includes(ability);
                                    return (
                                        <label
                                            key={ability}
                                            className={`inline-flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-xs font-medium transition ${
                                                checked
                                                    ? 'border-violet-500 bg-violet-500/12 text-violet-700 dark:text-violet-200'
                                                    : 'border-zinc-200 bg-zinc-50 text-zinc-600 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-400'
                                            }`}
                                        >
                                            <input
                                                type="checkbox"
                                                checked={checked}
                                                onChange={() => toggleAbility(ability)}
                                                className="rounded border-zinc-300 text-violet-600 focus:ring-violet-500 dark:border-zinc-700 dark:bg-zinc-900"
                                            />
                                            <span className="font-mono">{ability}</span>
                                        </label>
                                    );
                                })}
                            </div>
                            {errors.abilities && <p className="mt-1 text-xs text-rose-500">{errors.abilities}</p>}
                        </div>

                        <div>
                            <div className="mb-2 flex items-center justify-between gap-2">
                                <span className="block text-xs font-medium text-zinc-600 dark:text-zinc-300">
                                    Vault Grants (required, select at least 1)
                                </span>
                                <Link
                                    href="/vaults"
                                    className="text-[11px] font-medium text-violet-600 hover:underline dark:text-violet-400"
                                >
                                    Manage vaults
                                </Link>
                            </div>
                            {availableVaults.length === 0 ? (
                                <p className="rounded-lg border border-dashed border-zinc-300 px-3 py-2.5 text-xs text-zinc-500 dark:border-zinc-800 dark:text-zinc-400">
                                    No active vaults available. Create a vault before generating a token.
                                </p>
                            ) : (
                                <div className="flex flex-wrap gap-2.5">
                                    {availableVaults.map((vault) => {
                                        const checked = data.vault_ids.includes(vault.id);
                                        return (
                                            <label
                                                key={vault.id}
                                                className={`inline-flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2 text-xs font-medium transition ${
                                                    checked
                                                        ? 'border-emerald-500 bg-emerald-500/12 text-emerald-800 dark:text-emerald-200'
                                                        : 'border-zinc-200 bg-zinc-50 text-zinc-600 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-400'
                                                }`}
                                            >
                                                <input
                                                    type="checkbox"
                                                    checked={checked}
                                                    onChange={() => toggleVault(vault.id)}
                                                    className="rounded border-zinc-300 text-emerald-600 focus:ring-emerald-500 dark:border-zinc-700 dark:bg-zinc-900"
                                                />
                                                <Database className="h-3.5 w-3.5 shrink-0 opacity-75" />
                                                <span>{vault.name}</span>
                                                <span className="font-mono text-[10px] opacity-75">({vault.slug})</span>
                                            </label>
                                        );
                                    })}
                                </div>
                            )}
                            {errors.vault_ids && <p className="mt-1 text-xs text-rose-500">{errors.vault_ids}</p>}
                        </div>

                        <button
                            type="submit"
                            disabled={processing || data.abilities.length === 0 || data.vault_ids.length === 0}
                            className="inline-flex items-center gap-2 rounded-lg bg-violet-600 px-4 py-2 text-sm font-medium text-white transition hover:bg-violet-500 disabled:opacity-50"
                        >
                            <KeyRound className="h-4 w-4" />
                            <span>{processing ? 'Generating...' : 'Generate Token'}</span>
                        </button>
                    </form>
                </section>

                <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                    <h2 className="mb-4 flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                        <Shield className="h-4 w-4 text-emerald-400" />
                        <span>Active Tokens ({tokens.length})</span>
                    </h2>

                    {tokens.length === 0 ? (
                        <p className="py-6 text-center text-sm text-zinc-500 dark:text-zinc-400">
                            No API tokens created yet.
                        </p>
                    ) : (
                        <div className="divide-y divide-zinc-100 dark:divide-zinc-800/80">
                            {tokens.map((token) => (
                                <div
                                    key={token.id}
                                    className="flex flex-wrap items-center justify-between gap-4 py-3 first:pt-0 last:pb-0"
                                >
                                    <div className="space-y-1">
                                        <div className="flex flex-wrap items-center gap-2">
                                            <span className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                                {token.name}
                                            </span>
                                            {token.abilities.map((ability) => (
                                                <span
                                                    key={ability}
                                                    className="rounded bg-violet-500/12 px-2 py-0.5 font-mono text-[11px] font-medium text-violet-700 dark:text-violet-300"
                                                >
                                                    {ability}
                                                </span>
                                            ))}
                                            {token.vaults && token.vaults.length > 0 ? (
                                                token.vaults.map((vault) => (
                                                    <span
                                                        key={vault.id}
                                                        className="inline-flex items-center gap-1 rounded bg-emerald-500/12 px-2 py-0.5 font-mono text-[11px] font-medium text-emerald-700 dark:text-emerald-300"
                                                        title={`Vault: ${vault.name}`}
                                                    >
                                                        <Database className="h-3 w-3" />
                                                        <span>{vault.slug}</span>
                                                    </span>
                                                ))
                                            ) : (
                                                <span className="rounded bg-amber-500/12 px-2 py-0.5 font-mono text-[11px] text-amber-700 dark:text-amber-300">
                                                    no vault grants
                                                </span>
                                            )}
                                        </div>
                                        <div className="flex flex-wrap gap-3 font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                                            <span>Created: {token.created_at.slice(0, 10)}</span>
                                            <span>
                                                Last used:{' '}
                                                {token.last_used_at ? token.last_used_at.slice(0, 10) : 'never'}
                                            </span>
                                            {token.expires_at && <span>Expires: {token.expires_at.slice(0, 10)}</span>}
                                        </div>
                                    </div>

                                    <button
                                        type="button"
                                        disabled={revokingId === token.id}
                                        onClick={() => handleRevoke(token.id)}
                                        className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium text-rose-600 transition hover:bg-rose-500/10 disabled:opacity-50 dark:border-zinc-800 dark:text-rose-400"
                                    >
                                        <Trash2 className="h-3.5 w-3.5" />
                                        <span>{revokingId === token.id ? 'Revoking...' : 'Revoke'}</span>
                                    </button>
                                </div>
                            ))}
                        </div>
                    )}
                </section>
            </div>
        </AppLayout>
    );
}
