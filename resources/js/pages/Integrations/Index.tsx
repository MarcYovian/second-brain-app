import { Head, Link, router, useForm, usePage } from '@inertiajs/react';
import {
    Activity,
    AlertTriangle,
    Check,
    Copy,
    Cpu,
    KeyRound,
    Plus,
    Search,
    ShieldCheck,
    Terminal,
    Trash2,
    X,
} from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import type { FormEvent } from 'react';

import AppLayout from '../../layouts/AppLayout';
import { useCurrentVault } from '../../lib/vaultRoutes';
import type { CreatedOAuthClient, IntegrationsIndexProps, SharedProps } from '../../types';

function CopyButton({ text, label = 'Copy' }: { text: string; label?: string }) {
    const [copied, setCopied] = useState(false);

    async function handleCopy() {
        try {
            await navigator.clipboard.writeText(text);
            setCopied(true);
            window.setTimeout(() => setCopied(false), 1800);
        } catch {
            // Clipboard API may be restricted in non-HTTPS contexts
        }
    }

    return (
        <button
            type="button"
            onClick={handleCopy}
            className="inline-flex items-center gap-1 rounded-md border border-zinc-200 bg-zinc-50 px-2 py-1 text-xs font-medium text-zinc-700 transition hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-300 dark:hover:bg-zinc-800"
        >
            {copied ? <Check className="h-3.5 w-3.5 text-emerald-500" /> : <Copy className="h-3.5 w-3.5" />}
            <span>{copied ? 'Copied' : label}</span>
        </button>
    );
}

function isCreatedOAuthClient(value: unknown): value is CreatedOAuthClient {
    if (!value || typeof value !== 'object') {
        return false;
    }
    const candidate = value as Record<string, unknown>;
    return typeof candidate.name === 'string' && typeof candidate.client_id === 'string';
}

export default function IntegrationsIndex({
    app_url,
    mcp_endpoint,
    subdomain_mcp_endpoint,
    capture_endpoint,
    web_clip_endpoint,
    daily_harvest_endpoint,
    telegram_webhook_endpoint,
    oauth_metadata_url,
    oauth_allow_dcr,
    oauth_clients,
    tools,
    audit_summary,
}: IntegrationsIndexProps) {
    const page = usePage<SharedProps>();
    const currentVault = useCurrentVault();
    const rawCreatedOAuth = page.flash?.created_oauth_client;
    const createdOAuthClient = isCreatedOAuthClient(rawCreatedOAuth) ? rawCreatedOAuth : null;

    const [bannerDismissed, setBannerDismissed] = useState(false);
    const [revokingClientId, setRevokingClientId] = useState<number | null>(null);
    const [toolFilter, setToolFilter] = useState('');

    const { data, setData, post, processing, errors, reset } = useForm({
        name: '',
        redirect_uris: '',
        is_public: false,
    });

    useEffect(() => {
        if (createdOAuthClient) {
            setBannerDismissed(false);
        }
    }, [createdOAuthClient?.client_id]);

    function handleCreateOAuthClient(event: FormEvent<HTMLFormElement>) {
        event.preventDefault();
        post('/oauth-clients', {
            preserveScroll: true,
            onSuccess: () => {
                reset();
            },
        });
    }

    function handleRevokeOAuthClient(id: number) {
        setRevokingClientId(id);
        router.delete(`/oauth-clients/${id}`, {
            preserveScroll: true,
            onFinish: () => setRevokingClientId(null),
        });
    }

    const filteredTools = useMemo(() => {
        const q = toolFilter.trim().toLowerCase();
        if (!q) {
            return tools;
        }
        return tools.filter((t) => t.name.toLowerCase().includes(q) || t.description.toLowerCase().includes(q));
    }, [tools, toolFilter]);

    const effectiveMcpEndpoint = currentVault ? `${app_url}/api/v/${currentVault.slug}/mcp` : mcp_endpoint;
    const effectiveOAuthMetadataUrl = currentVault
        ? `${app_url}/.well-known/oauth-protected-resource/api/v/${currentVault.slug}/mcp`
        : oauth_metadata_url;
    const effectiveCaptureEndpoint = currentVault ? `${app_url}/api/v/${currentVault.slug}/captures` : capture_endpoint;
    const effectiveWebClipEndpoint = currentVault
        ? `${app_url}/api/v/${currentVault.slug}/web-clips`
        : web_clip_endpoint;
    const dailyHarvestEndpoint =
        daily_harvest_endpoint ??
        (currentVault ? `${app_url}/api/v/${currentVault.slug}/daily-harvests` : `${app_url}/api/v1/daily-harvests`);

    const mcpClientConfig = useMemo(
        () =>
            JSON.stringify(
                {
                    mcpServers: {
                        [currentVault ? `second-brain-${currentVault.slug}` : 'second-brain']: {
                            url: effectiveMcpEndpoint,
                            headers: {
                                Authorization: 'Bearer <YOUR_MCP_TOKEN>',
                            },
                        },
                    },
                },
                null,
                2,
            ),
        [effectiveMcpEndpoint, currentVault],
    );

    const captureCurlSnippet = useMemo(
        () =>
            `curl -X POST "${effectiveCaptureEndpoint}" \\\n  -H "Authorization: Bearer <YOUR_CAPTURE_TOKEN>" \\\n  -H "Content-Type: application/json" \\\n  -d '{"title":"Quick Idea","text":"Captured from CLI","tags":["inbox"]}'`,
        [effectiveCaptureEndpoint],
    );

    const harvestCurlSnippet = useMemo(
        () =>
            `curl -X POST "${dailyHarvestEndpoint}" \\\n  -H "Authorization: Bearer <YOUR_HARVEST_TOKEN>" \\\n  -H "Content-Type: application/json" \\\n  -d '{"date":"2026-12-13","items":[{"source":"github","text":"Merged PR #42: Harvester endpoint","ref":"org/repo#42"}]}'`,
        [dailyHarvestEndpoint],
    );

    const endpoints = [
        ...(subdomain_mcp_endpoint
            ? [
                  {
                      name: 'Gemini Web / Subdomain MCP Endpoint',
                      url: subdomain_mcp_endpoint,
                      auth: 'OAuth 2.1 + PKCE (unique origin per vault) or Bearer token',
                  },
              ]
            : []),
        {
            name: 'MCP Streamable HTTP',
            url: effectiveMcpEndpoint,
            auth: 'Bearer token (ability: mcp) or OAuth 2.1 + PKCE',
        },
        {
            name: 'OAuth Protected Resource Metadata',
            url: effectiveOAuthMetadataUrl,
            auth: 'Public RFC 9728 discovery',
        },
        { name: 'Capture Inbox Note', url: effectiveCaptureEndpoint, auth: 'Bearer token (ability: capture)' },
        { name: 'Web Clipper', url: effectiveWebClipEndpoint, auth: 'Bearer token (ability: capture)' },
        { name: 'Daily Activity Harvester', url: dailyHarvestEndpoint, auth: 'Bearer token (ability: harvest)' },
        { name: 'Telegram Webhook', url: telegram_webhook_endpoint, auth: 'Header: X-Telegram-Bot-Api-Secret-Token' },
    ];

    return (
        <AppLayout>
            <Head title="Integrations & MCP" />

            <div className="mx-auto max-w-6xl space-y-6">
                <header className="flex flex-wrap items-center justify-between gap-4">
                    <div>
                        <h1 className="text-2xl font-semibold tracking-tight text-zinc-900 dark:text-zinc-100">
                            Integrations &amp; MCP
                        </h1>
                        <p className="mt-0.5 text-sm text-zinc-500 dark:text-zinc-400">
                            Connect Gemini Web, Claude, ChatGPT, Cursor, OpenCode, Web Clippers, or Telegram to{' '}
                            {app_url}.
                        </p>
                    </div>
                    <Link
                        href="/api-tokens"
                        className="inline-flex items-center gap-2 rounded-lg bg-violet-600 px-3.5 py-2 text-sm font-medium text-white transition hover:bg-violet-500"
                    >
                        <KeyRound className="h-4 w-4" />
                        <span>Manage API Tokens</span>
                    </Link>
                </header>

                <section className="grid grid-cols-1 gap-4 md:grid-cols-2">
                    {endpoints.map((ep) => (
                        <div
                            key={ep.name}
                            className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70"
                        >
                            <div className="flex items-center justify-between gap-2">
                                <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">{ep.name}</h2>
                                <CopyButton text={ep.url} />
                            </div>
                            <p className="mt-2 truncate rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 font-mono text-xs text-zinc-800 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-200">
                                {ep.url}
                            </p>
                            <p className="mt-2 text-xs text-zinc-500 dark:text-zinc-400">{ep.auth}</p>
                        </div>
                    ))}
                </section>

                <section className="space-y-4 rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                    <div className="flex flex-wrap items-start justify-between gap-3">
                        <div>
                            <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                <ShieldCheck className="h-4 w-4 text-violet-400" />
                                <span>OAuth 2.1 MCP Clients (Gemini Web / Claude / ChatGPT)</span>
                            </h2>
                            <p className="mt-0.5 text-xs text-zinc-500 dark:text-zinc-400">
                                Register web MCP connectors that require OAuth 2.1 + PKCE (S256). Dynamic Client
                                Registration (RFC 7591) is currently {oauth_allow_dcr ? 'enabled' : 'disabled'}.
                            </p>
                        </div>
                    </div>

                    {createdOAuthClient && !bannerDismissed && (
                        <div
                            role="alert"
                            className="rounded-xl border border-amber-500/40 bg-amber-500/10 p-4 text-sm text-amber-950 dark:text-amber-100"
                        >
                            <div className="flex items-start justify-between gap-3">
                                <div className="flex items-start gap-2.5">
                                    <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0 text-amber-500" />
                                    <div>
                                        <h3 className="font-semibold">
                                            Copy OAuth credentials for {createdOAuthClient.name}
                                        </h3>
                                        <p className="mt-0.5 text-xs text-amber-800 dark:text-amber-200">
                                            The Client Secret is only shown once. Store it now before leaving this page.
                                        </p>
                                    </div>
                                </div>
                                <button
                                    type="button"
                                    onClick={() => setBannerDismissed(true)}
                                    className="rounded p-1 text-amber-700 hover:bg-amber-500/20 dark:text-amber-300"
                                    aria-label="Dismiss OAuth credentials banner"
                                >
                                    <X className="h-4 w-4" />
                                </button>
                            </div>

                            <div className="mt-3 space-y-2">
                                <div className="flex flex-wrap items-center gap-2">
                                    <span className="w-24 shrink-0 text-xs font-medium">Client ID</span>
                                    <code className="flex-1 overflow-x-auto rounded-lg border border-amber-500/30 bg-white px-3 py-1.5 font-mono text-xs text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
                                        {createdOAuthClient.client_id}
                                    </code>
                                    <CopyButton text={createdOAuthClient.client_id} label="Copy ID" />
                                </div>
                                {createdOAuthClient.client_secret && (
                                    <div className="flex flex-wrap items-center gap-2">
                                        <span className="w-24 shrink-0 text-xs font-medium">Client Secret</span>
                                        <code className="flex-1 overflow-x-auto rounded-lg border border-amber-500/30 bg-white px-3 py-1.5 font-mono text-xs text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
                                            {createdOAuthClient.client_secret}
                                        </code>
                                        <CopyButton text={createdOAuthClient.client_secret} label="Copy Secret" />
                                    </div>
                                )}
                            </div>
                        </div>
                    )}

                    <form
                        onSubmit={handleCreateOAuthClient}
                        className="grid grid-cols-1 gap-4 border-t border-zinc-100 pt-4 md:grid-cols-2 dark:border-zinc-800/80"
                    >
                        <div>
                            <label
                                htmlFor="oauth-client-name"
                                className="mb-1 block text-xs font-medium text-zinc-600 dark:text-zinc-300"
                            >
                                Client Name
                            </label>
                            <input
                                id="oauth-client-name"
                                type="text"
                                required
                                value={data.name}
                                onChange={(event) => setData('name', event.target.value)}
                                placeholder="e.g. Gemini Web"
                                className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 text-sm text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                            {errors.name && <p className="mt-1 text-xs text-rose-500">{errors.name}</p>}
                        </div>

                        <div>
                            <label
                                htmlFor="oauth-redirect-uris"
                                className="mb-1 block text-xs font-medium text-zinc-600 dark:text-zinc-300"
                            >
                                Redirect URI(s) (one per line or comma-separated)
                            </label>
                            <input
                                id="oauth-redirect-uris"
                                type="text"
                                required
                                value={data.redirect_uris}
                                onChange={(event) => setData('redirect_uris', event.target.value)}
                                placeholder="https://oauth-redirect.googleusercontent.com/r/..."
                                className="w-full rounded-lg border border-zinc-200 bg-zinc-50 px-3 py-2 font-mono text-xs text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                            {errors.redirect_uris && (
                                <p className="mt-1 text-xs text-rose-500">{errors.redirect_uris}</p>
                            )}
                        </div>

                        <div className="flex flex-wrap items-center justify-between gap-3 md:col-span-2">
                            <label className="inline-flex cursor-pointer items-center gap-2 text-xs text-zinc-600 dark:text-zinc-400">
                                <input
                                    type="checkbox"
                                    checked={data.is_public}
                                    onChange={(event) => setData('is_public', event.target.checked)}
                                    className="rounded border-zinc-300 text-violet-600 focus:ring-violet-500 dark:border-zinc-700 dark:bg-zinc-950"
                                />
                                <span>Public PKCE client (no Client Secret, for CLI/SPA connectors)</span>
                            </label>

                            <button
                                type="submit"
                                disabled={processing}
                                className="inline-flex items-center gap-2 rounded-lg bg-violet-600 px-4 py-2 text-xs font-medium text-white transition hover:bg-violet-500 disabled:opacity-50"
                            >
                                <Plus className="h-3.5 w-3.5" />
                                <span>{processing ? 'Registering...' : 'Register OAuth Client'}</span>
                            </button>
                        </div>
                    </form>

                    {oauth_clients.length > 0 && (
                        <div className="divide-y divide-zinc-100 border-t border-zinc-100 pt-3 dark:divide-zinc-800/80 dark:border-zinc-800/80">
                            {oauth_clients.map((client) => (
                                <div
                                    key={client.id}
                                    className="flex flex-wrap items-center justify-between gap-4 py-3 first:pt-1 last:pb-0"
                                >
                                    <div className="space-y-1">
                                        <div className="flex flex-wrap items-center gap-2">
                                            <span className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                                {client.name}
                                            </span>
                                            <span className="rounded bg-violet-500/12 px-2 py-0.5 font-mono text-[11px] font-medium text-violet-700 dark:text-violet-300">
                                                {client.is_public ? 'PKCE public' : 'Confidential'}
                                            </span>
                                            {client.is_dynamic && (
                                                <span className="rounded bg-zinc-500/12 px-2 py-0.5 font-mono text-[11px] text-zinc-600 dark:text-zinc-400">
                                                    DCR
                                                </span>
                                            )}
                                        </div>
                                        <p className="font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                                            client_id: {client.client_id}
                                        </p>
                                        <p className="font-mono text-[11px] break-all text-zinc-500 dark:text-zinc-400">
                                            redirect_uris: {client.redirect_uris.join(', ')}
                                        </p>
                                        <p className="font-mono text-[11px] text-zinc-400 dark:text-zinc-500">
                                            Created: {client.created_at.slice(0, 10)} | Last used:{' '}
                                            {client.last_used_at ? client.last_used_at.slice(0, 10) : 'never'}
                                        </p>
                                    </div>

                                    <button
                                        type="button"
                                        disabled={revokingClientId === client.id}
                                        onClick={() => handleRevokeOAuthClient(client.id)}
                                        className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 px-3 py-1.5 text-xs font-medium text-rose-600 transition hover:bg-rose-500/10 disabled:opacity-50 dark:border-zinc-800 dark:text-rose-400"
                                    >
                                        <Trash2 className="h-3.5 w-3.5" />
                                        <span>{revokingClientId === client.id ? 'Revoking...' : 'Revoke'}</span>
                                    </button>
                                </div>
                            ))}
                        </div>
                    )}
                </section>

                <section className="grid grid-cols-1 gap-4 lg:grid-cols-2">
                    <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="mb-3 flex items-center justify-between">
                            <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                <Cpu className="h-4 w-4 text-violet-400" />
                                <span>MCP Client JSON Snippet</span>
                            </h2>
                            <CopyButton text={mcpClientConfig} />
                        </div>
                        <pre className="overflow-x-auto rounded-lg border border-zinc-200 bg-zinc-950 p-3 font-mono text-xs text-zinc-200 dark:border-zinc-800">
                            <code>{mcpClientConfig}</code>
                        </pre>
                    </div>

                    <div className="rounded-xl border border-zinc-200 bg-white p-4 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="mb-3 flex items-center justify-between">
                            <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                <Terminal className="h-4 w-4 text-emerald-400" />
                                <span>Capture API cURL Example</span>
                            </h2>
                            <CopyButton text={captureCurlSnippet} />
                        </div>
                        <pre className="overflow-x-auto rounded-lg border border-zinc-200 bg-zinc-950 p-3 font-mono text-xs text-zinc-200 dark:border-zinc-800">
                            <code>{captureCurlSnippet}</code>
                        </pre>
                    </div>

                    <div className="rounded-xl border border-zinc-200 bg-white p-4 lg:col-span-2 dark:border-zinc-800 dark:bg-zinc-900/70">
                        <div className="mb-3 flex items-center justify-between">
                            <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                <Terminal className="h-4 w-4 text-violet-400" />
                                <span>
                                    Daily Harvester API cURL Example (POST{' '}
                                    {currentVault
                                        ? `/api/v/${currentVault.slug}/daily-harvests`
                                        : '/api/v1/daily-harvests'}
                                    )
                                </span>
                            </h2>
                            <CopyButton text={harvestCurlSnippet} />
                        </div>
                        <pre className="overflow-x-auto rounded-lg border border-zinc-200 bg-zinc-950 p-3 font-mono text-xs text-zinc-200 dark:border-zinc-800">
                            <code>{harvestCurlSnippet}</code>
                        </pre>
                    </div>
                </section>

                <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                    <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
                        <div>
                            <h2 className="flex items-center gap-2 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                <Activity className="h-4 w-4 text-violet-400" />
                                <span>MCP Agent Usage (Last {audit_summary.window_days} Days)</span>
                            </h2>
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">
                                Vault-scoped operational metrics without storing note contents or raw tool arguments.
                            </p>
                        </div>

                        <div className="flex items-center gap-3 text-xs">
                            <span className="rounded-md border border-zinc-200 bg-zinc-50 px-2.5 py-1 font-medium text-zinc-700 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-300">
                                {audit_summary.total_calls} calls
                            </span>
                            <span className="rounded-md border border-zinc-200 bg-zinc-50 px-2.5 py-1 font-medium text-zinc-700 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-300">
                                {audit_summary.error_count} errors ({audit_summary.error_rate.toFixed(1)}%)
                            </span>
                        </div>
                    </div>

                    {audit_summary.total_calls === 0 ? (
                        <p className="rounded-lg border border-dashed border-zinc-200 px-4 py-5 text-center text-xs text-zinc-500 dark:border-zinc-800 dark:text-zinc-400">
                            No MCP tool invocations recorded for this vault in the last {audit_summary.window_days}{' '}
                            days.
                        </p>
                    ) : (
                        <div className="grid gap-4 lg:grid-cols-2">
                            <div>
                                <h3 className="mb-2 text-xs font-semibold tracking-wide text-zinc-500 uppercase dark:text-zinc-400">
                                    Top Tools
                                </h3>
                                <div className="divide-y divide-zinc-100 rounded-lg border border-zinc-200 dark:divide-zinc-800/80 dark:border-zinc-800">
                                    {audit_summary.top_tools.map((row) => (
                                        <div
                                            key={row.tool}
                                            className="flex items-center justify-between px-3 py-2 text-xs"
                                        >
                                            <code className="font-mono font-semibold text-violet-600 dark:text-violet-400">
                                                {row.tool}
                                            </code>
                                            <div className="flex items-center gap-3 text-zinc-600 dark:text-zinc-300">
                                                <span>{row.total} calls</span>
                                                {row.errors > 0 && (
                                                    <span className="text-rose-600 dark:text-rose-400">
                                                        {row.errors} err
                                                    </span>
                                                )}
                                            </div>
                                        </div>
                                    ))}
                                </div>
                            </div>

                            <div>
                                <h3 className="mb-2 text-xs font-semibold tracking-wide text-zinc-500 uppercase dark:text-zinc-400">
                                    Activity by Token
                                </h3>
                                <div className="divide-y divide-zinc-100 rounded-lg border border-zinc-200 dark:divide-zinc-800/80 dark:border-zinc-800">
                                    {audit_summary.token_activity.map((row) => (
                                        <div
                                            key={`${row.api_token_id ?? 'oauth'}-${row.token_name}`}
                                            className="flex items-center justify-between px-3 py-2 text-xs"
                                        >
                                            <div className="min-w-0">
                                                <div className="truncate font-medium text-zinc-900 dark:text-zinc-100">
                                                    {row.token_name}
                                                </div>
                                                <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                                                    Last call: {new Date(row.last_called_at).toLocaleString()}
                                                </div>
                                            </div>
                                            <div className="ml-3 flex shrink-0 items-center gap-3 text-zinc-600 dark:text-zinc-300">
                                                <span>{row.total} calls</span>
                                                {row.errors > 0 && (
                                                    <span className="text-rose-600 dark:text-rose-400">
                                                        {row.errors} err
                                                    </span>
                                                )}
                                            </div>
                                        </div>
                                    ))}
                                </div>
                            </div>
                        </div>
                    )}
                </section>

                <section className="rounded-xl border border-zinc-200 bg-white p-5 dark:border-zinc-800 dark:bg-zinc-900/70">
                    <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
                        <div>
                            <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                Available MCP Tools ({tools.length})
                            </h2>
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">
                                Tools exposed over POST {effectiveMcpEndpoint} for authenticated MCP clients.
                            </p>
                        </div>

                        <div className="relative w-full sm:w-64">
                            <Search className="pointer-events-none absolute top-2.5 left-3 h-3.5 w-3.5 text-zinc-400" />
                            <input
                                type="text"
                                value={toolFilter}
                                onChange={(event) => setToolFilter(event.target.value)}
                                placeholder="Filter tools..."
                                className="w-full rounded-lg border border-zinc-200 bg-zinc-50 py-1.5 pr-3 pl-8 text-xs text-zinc-900 outline-none focus:border-violet-500 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-100"
                            />
                        </div>
                    </div>

                    <div className="divide-y divide-zinc-100 dark:divide-zinc-800/80">
                        {filteredTools.map((tool) => (
                            <div
                                key={tool.name}
                                className="flex flex-col gap-1 py-2.5 sm:flex-row sm:items-baseline sm:gap-4"
                            >
                                <code className="w-56 shrink-0 font-mono text-xs font-semibold text-violet-600 dark:text-violet-400">
                                    {tool.name}
                                </code>
                                <p className="text-xs text-zinc-600 dark:text-zinc-300">{tool.description}</p>
                            </div>
                        ))}
                    </div>
                </section>
            </div>
        </AppLayout>
    );
}
