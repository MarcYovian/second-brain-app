import { Head, Link } from '@inertiajs/react';
import { Check, Copy, Cpu, KeyRound, Search, Terminal } from 'lucide-react';
import { useMemo, useState } from 'react';

import AppLayout from '../../layouts/AppLayout';
import type { IntegrationsIndexProps } from '../../types';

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

export default function IntegrationsIndex({
    app_url,
    mcp_endpoint,
    capture_endpoint,
    web_clip_endpoint,
    telegram_webhook_endpoint,
    tools,
}: IntegrationsIndexProps) {
    const [toolFilter, setToolFilter] = useState('');

    const filteredTools = useMemo(() => {
        const q = toolFilter.trim().toLowerCase();
        if (!q) {
            return tools;
        }
        return tools.filter((t) => t.name.toLowerCase().includes(q) || t.description.toLowerCase().includes(q));
    }, [tools, toolFilter]);

    const mcpClientConfig = useMemo(
        () =>
            JSON.stringify(
                {
                    mcpServers: {
                        'second-brain': {
                            url: mcp_endpoint,
                            headers: {
                                Authorization: 'Bearer <YOUR_MCP_TOKEN>',
                            },
                        },
                    },
                },
                null,
                2,
            ),
        [mcp_endpoint],
    );

    const captureCurlSnippet = useMemo(
        () =>
            `curl -X POST "${capture_endpoint}" \\\n  -H "Authorization: Bearer <YOUR_CAPTURE_TOKEN>" \\\n  -H "Content-Type: application/json" \\\n  -d '{"title":"Quick Idea","text":"Captured from CLI","tags":["inbox"]}'`,
        [capture_endpoint],
    );

    const dailyHarvestEndpoint = `${app_url}/api/v1/daily-harvests`;

    const harvestCurlSnippet = useMemo(
        () =>
            `curl -X POST "${dailyHarvestEndpoint}" \\\n  -H "Authorization: Bearer <YOUR_HARVEST_TOKEN>" \\\n  -H "Content-Type: application/json" \\\n  -d '{"date":"2026-12-13","items":[{"source":"github","text":"Merged PR #42: Harvester endpoint","ref":"org/repo#42"}]}'`,
        [dailyHarvestEndpoint],
    );

    const endpoints = [
        { name: 'MCP Streamable HTTP', url: mcp_endpoint, auth: 'Bearer token (ability: mcp)' },
        { name: 'Capture Inbox Note', url: capture_endpoint, auth: 'Bearer token (ability: capture)' },
        { name: 'Web Clipper', url: web_clip_endpoint, auth: 'Bearer token (ability: capture)' },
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
                            Connect Claude Desktop, Cursor, OpenCode, Web Clippers, or Telegram to {app_url}.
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
                                <span>Daily Harvester API cURL Example (POST /api/v1/daily-harvests)</span>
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
                            <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                Available MCP Tools ({tools.length})
                            </h2>
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">
                                Tools exposed over POST {mcp_endpoint} for authenticated MCP clients.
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
