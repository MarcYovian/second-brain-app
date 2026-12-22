import { Head, Link, useForm } from '@inertiajs/react';
import { ArrowLeft, Bell, Database, Globe, Plus, RotateCcw, Star } from 'lucide-react';
import { useState } from 'react';
import type { FormEvent } from 'react';

import AppLayout from '../../layouts/AppLayout';
import type { VaultKind, VaultsCreateProps } from '../../types';

const VAULT_KINDS: Array<{ value: VaultKind; label: string; description: string }> = [
    {
        value: 'personal',
        label: 'Personal',
        description: 'Private knowledge base, daily notes, and personal projects.',
    },
    {
        value: 'work',
        label: 'Work',
        description: 'Professional workspace with strict confidentiality AGENTS.md defaults.',
    },
    {
        value: 'freelance',
        label: 'Freelance',
        description: 'Client deliverables, contracts, and independent project notes.',
    },
];

function deriveSlug(raw: string): string {
    return raw
        .toLowerCase()
        .normalize('NFKD')
        .replace(/[\u0300-\u036f]/g, '')
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-+|-+$/g, '')
        .replace(/-{2,}/g, '-')
        .slice(0, 32);
}

function sanitizeSlugInput(raw: string): string {
    return raw
        .toLowerCase()
        .replace(/[^a-z0-9-]/g, '')
        .replace(/-{2,}/g, '-')
        .slice(0, 32);
}

export default function VaultsCreate({ app_url, vault_host_suffix }: VaultsCreateProps) {
    const [slugEdited, setSlugEdited] = useState(false);

    const { data, setData, post, processing, errors } = useForm<{
        name: string;
        slug: string;
        kind: VaultKind;
        is_default: boolean;
        notify_telegram: boolean;
        custom_host: string;
    }>({
        name: '',
        slug: '',
        kind: 'personal',
        is_default: false,
        notify_telegram: false,
        custom_host: '',
    });

    const baseAppUrl = (app_url ?? '').replace(/\/+$/, '');
    const scheme = baseAppUrl.startsWith('http://') ? 'http' : 'https';
    const mcpPreview = `${baseAppUrl}/api/v/${data.slug || '<slug>'}/mcp`;
    const trimmedCustomHost = data.custom_host.trim().toLowerCase();
    const subdomainHostPreview = trimmedCustomHost
        ? trimmedCustomHost
        : vault_host_suffix
          ? `${data.slug || '<slug>'}${vault_host_suffix}`
          : null;
    const subdomainMcpPreview = subdomainHostPreview ? `${scheme}://${subdomainHostPreview}/api/mcp` : null;

    function handleNameChange(nextName: string) {
        if (!slugEdited) {
            setData((prev) => ({
                ...prev,
                name: nextName,
                slug: deriveSlug(nextName),
            }));
        } else {
            setData('name', nextName);
        }
    }

    function handleSlugChange(nextSlug: string) {
        setSlugEdited(true);
        setData('slug', sanitizeSlugInput(nextSlug));
    }

    function resetSlugFromName() {
        setSlugEdited(false);
        setData('slug', deriveSlug(data.name));
    }

    function handleSubmit(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        post('/vaults');
    }

    return (
        <AppLayout>
            <Head title="Create Vault" />

            <div className="mx-auto max-w-3xl space-y-6">
                <header className="flex flex-wrap items-center justify-between gap-3">
                    <div className="flex items-center gap-3">
                        <Link
                            href="/vaults"
                            className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium text-zinc-600 hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900"
                        >
                            <ArrowLeft className="h-3.5 w-3.5" />
                            <span>Back</span>
                        </Link>
                        <div>
                            <h1 className="text-xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                                Create New Vault
                            </h1>
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">
                                Provisions an isolated PARA folder, Git repository, and database scope automatically.
                            </p>
                        </div>
                    </div>
                </header>

                <form
                    onSubmit={handleSubmit}
                    className="space-y-6 rounded-xl border border-zinc-200 bg-white p-6 dark:border-zinc-800 dark:bg-zinc-900/70"
                >
                    <div className="grid grid-cols-1 gap-5 sm:grid-cols-2">
                        <div>
                            <label
                                htmlFor="vault-name"
                                className="mb-1.5 block text-xs font-medium text-zinc-700 dark:text-zinc-300"
                            >
                                Display Name
                            </label>
                            <input
                                id="vault-name"
                                type="text"
                                required
                                maxLength={120}
                                value={data.name}
                                onChange={(event) => handleNameChange(event.target.value)}
                                placeholder="e.g. Kantor Utama"
                                className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                            {errors.name && <p className="mt-1 text-xs text-rose-500">{errors.name}</p>}
                        </div>

                        <div>
                            <div className="mb-1.5 flex items-center justify-between gap-2">
                                <label
                                    htmlFor="vault-slug"
                                    className="block text-xs font-medium text-zinc-700 dark:text-zinc-300"
                                >
                                    Slug (Immutable)
                                </label>
                                {slugEdited && (
                                    <button
                                        type="button"
                                        onClick={resetSlugFromName}
                                        className="inline-flex items-center gap-1 text-[11px] font-medium text-violet-600 hover:underline dark:text-violet-400"
                                    >
                                        <RotateCcw className="h-3 w-3" />
                                        <span>Sync from name</span>
                                    </button>
                                )}
                            </div>
                            <input
                                id="vault-slug"
                                type="text"
                                required
                                minLength={2}
                                maxLength={32}
                                pattern="[a-z0-9][a-z0-9-]{1,31}"
                                value={data.slug}
                                onChange={(event) => handleSlugChange(event.target.value)}
                                placeholder="kantor-utama"
                                className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 font-mono text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                            <p className="mt-1 text-[11px] text-zinc-500 dark:text-zinc-400">
                                Lowercase letters, numbers, and hyphens only (2-32 chars). Cannot be changed later.
                            </p>
                            {errors.slug && <p className="mt-1 text-xs text-rose-500">{errors.slug}</p>}
                        </div>
                    </div>

                    <div className="space-y-2 rounded-xl border border-violet-500/25 bg-violet-500/5 p-3.5">
                        <div className="flex items-center gap-2 text-xs font-medium text-violet-700 dark:text-violet-300">
                            <Globe className="h-3.5 w-3.5" />
                            <span>Live MCP Endpoint Preview</span>
                        </div>
                        <div className="space-y-1.5">
                            {subdomainMcpPreview && (
                                <div>
                                    <span className="block text-[10px] font-medium tracking-wide text-zinc-500 uppercase dark:text-zinc-400">
                                        Subdomain MCP URL (Gemini Web / OAuth)
                                    </span>
                                    <code className="block overflow-x-auto font-mono text-xs text-zinc-800 dark:text-zinc-200">
                                        {subdomainMcpPreview}
                                    </code>
                                </div>
                            )}
                            <div>
                                <span className="block text-[10px] font-medium tracking-wide text-zinc-500 uppercase dark:text-zinc-400">
                                    Path MCP URL (CLI / IDE / Bearer Token)
                                </span>
                                <code className="block overflow-x-auto font-mono text-xs text-zinc-800 dark:text-zinc-200">
                                    {mcpPreview}
                                </code>
                            </div>
                        </div>
                    </div>

                    <div>
                        <label
                            htmlFor="vault-custom-host"
                            className="mb-1 block text-xs font-medium text-zinc-700 dark:text-zinc-300"
                        >
                            Custom MCP Hostname (optional)
                        </label>
                        <input
                            id="vault-custom-host"
                            type="text"
                            value={data.custom_host}
                            onChange={(event) => setData('custom_host', event.target.value)}
                            placeholder={
                                vault_host_suffix ? `Leave blank for <slug>${vault_host_suffix}` : 'work.example.com'
                            }
                            className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 font-mono text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                        />
                        <p className="mt-1 text-[11px] text-zinc-500 dark:text-zinc-400">
                            Bare domain only (no https://, port, or path). Overrides VAULT_HOST_SUFFIX for this vault.
                        </p>
                        {errors.custom_host && <p className="mt-1 text-xs text-rose-500">{errors.custom_host}</p>}
                    </div>

                    <div>
                        <span className="mb-2 block text-xs font-medium text-zinc-700 dark:text-zinc-300">
                            Vault Kind
                        </span>
                        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
                            {VAULT_KINDS.map((option) => {
                                const selected = data.kind === option.value;
                                return (
                                    <label
                                        key={option.value}
                                        className={`cursor-pointer rounded-xl border p-3.5 transition ${
                                            selected
                                                ? 'border-violet-500 bg-violet-500/10'
                                                : 'border-zinc-200 bg-zinc-50 hover:border-zinc-300 dark:border-zinc-800 dark:bg-zinc-950 dark:hover:border-zinc-700'
                                        }`}
                                    >
                                        <div className="flex items-center gap-2">
                                            <input
                                                type="radio"
                                                name="kind"
                                                value={option.value}
                                                checked={selected}
                                                onChange={() => setData('kind', option.value)}
                                                className="text-violet-600 focus:ring-violet-500"
                                            />
                                            <span className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                                {option.label}
                                            </span>
                                        </div>
                                        <p className="mt-1.5 text-xs text-zinc-500 dark:text-zinc-400">
                                            {option.description}
                                        </p>
                                    </label>
                                );
                            })}
                        </div>
                        {errors.kind && <p className="mt-1 text-xs text-rose-500">{errors.kind}</p>}
                    </div>

                    <div className="space-y-3 border-t border-zinc-200 pt-4 dark:border-zinc-800">
                        <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-zinc-200 bg-zinc-50 p-3 dark:border-zinc-800 dark:bg-zinc-950">
                            <input
                                type="checkbox"
                                checked={data.is_default}
                                onChange={(event) => setData('is_default', event.target.checked)}
                                className="mt-0.5 rounded border-zinc-300 text-violet-600 focus:ring-violet-500 dark:border-zinc-700 dark:bg-zinc-900"
                            />
                            <div className="text-xs">
                                <div className="flex items-center gap-1.5 font-semibold text-zinc-900 dark:text-zinc-100">
                                    <Star className="h-3.5 w-3.5 text-amber-500" />
                                    <span>Set as default vault</span>
                                </div>
                                <p className="mt-0.5 text-zinc-500 dark:text-zinc-400">
                                    Root URL redirects and unprefixed Telegram captures route to your default vault.
                                </p>
                            </div>
                        </label>

                        <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-zinc-200 bg-zinc-50 p-3 dark:border-zinc-800 dark:bg-zinc-950">
                            <input
                                type="checkbox"
                                checked={data.notify_telegram}
                                onChange={(event) => setData('notify_telegram', event.target.checked)}
                                className="mt-0.5 rounded border-zinc-300 text-violet-600 focus:ring-violet-500 dark:border-zinc-700 dark:bg-zinc-900"
                            />
                            <div className="text-xs">
                                <div className="flex items-center gap-1.5 font-semibold text-zinc-900 dark:text-zinc-100">
                                    <Bell className="h-3.5 w-3.5 text-sky-500" />
                                    <span>Enable Telegram daily reminders</span>
                                </div>
                                <p className="mt-0.5 text-zinc-500 dark:text-zinc-400">
                                    Include tasks and daily summaries from this vault in scheduled Telegram digests.
                                </p>
                            </div>
                        </label>
                    </div>

                    <div className="flex items-center justify-end gap-3 border-t border-zinc-200 pt-4 dark:border-zinc-800">
                        <Link
                            href="/vaults"
                            className="rounded-lg border border-zinc-200 px-4 py-2 text-sm font-medium text-zinc-600 transition hover:bg-zinc-100 dark:border-zinc-800 dark:text-zinc-300 dark:hover:bg-zinc-900"
                        >
                            Cancel
                        </Link>
                        <button
                            type="submit"
                            disabled={processing || !data.name.trim() || data.slug.length < 2}
                            className="inline-flex items-center gap-2 rounded-lg bg-violet-600 px-4 py-2 text-sm font-medium text-white transition hover:bg-violet-500 disabled:opacity-50"
                        >
                            {processing ? <Database className="h-4 w-4 animate-pulse" /> : <Plus className="h-4 w-4" />}
                            <span>{processing ? 'Provisioning...' : 'Create Vault'}</span>
                        </button>
                    </div>
                </form>
            </div>
        </AppLayout>
    );
}
