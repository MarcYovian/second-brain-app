import { Head, useForm } from '@inertiajs/react';
import { BrainCircuit, Check, Database, Globe, ShieldCheck, X } from 'lucide-react';
import { useState } from 'react';

import type { OAuthAuthorizeProps } from '../../types';

export default function OAuthAuthorize({
    client_name,
    client_id,
    redirect_uri,
    scope,
    state,
    code_challenge,
    code_challenge_method,
    resource,
    mcp_endpoint,
    vault,
}: OAuthAuthorizeProps) {
    const [pendingDecision, setPendingDecision] = useState<'approve' | 'deny' | null>(null);

    const { post, processing, transform } = useForm({
        client_id,
        redirect_uri,
        decision: 'approve',
        scope,
        state: state ?? '',
        code_challenge,
        code_challenge_method,
        resource,
    });

    function submitDecision(decision: 'approve' | 'deny') {
        setPendingDecision(decision);
        transform((current) => ({
            ...current,
            decision,
        }));
        post('/oauth/authorize');
    }

    return (
        <>
            <Head title={`Authorize ${client_name}`} />

            <div className="flex min-h-screen items-center justify-center bg-zinc-50 p-6 text-zinc-900 dark:bg-zinc-950 dark:text-zinc-100">
                <main className="w-full max-w-lg rounded-2xl border border-zinc-200 bg-white p-8 shadow-xl dark:border-zinc-800 dark:bg-zinc-900">
                    <div className="mb-6 flex items-center gap-3">
                        <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-violet-600 text-white shadow-sm">
                            <BrainCircuit className="h-5 w-5" />
                        </div>
                        <div>
                            <h1 className="text-lg font-semibold tracking-tight">Authorize MCP Access</h1>
                            <p className="text-xs text-zinc-500 dark:text-zinc-400">
                                Review permissions before connecting this client to your Second Brain vault.
                            </p>
                        </div>
                    </div>

                    <div className="space-y-4 rounded-xl border border-zinc-200 bg-zinc-50 p-4 dark:border-zinc-800 dark:bg-zinc-950">
                        <div>
                            <span className="text-[11px] font-medium tracking-wide text-zinc-500 uppercase dark:text-zinc-400">
                                Application
                            </span>
                            <p className="mt-0.5 text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                {client_name}
                            </p>
                            <p className="mt-0.5 font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                                client_id: {client_id}
                            </p>
                        </div>

                        {vault && (
                            <div className="border-t border-zinc-200 pt-3 dark:border-zinc-800">
                                <span className="text-[11px] font-medium tracking-wide text-zinc-500 uppercase dark:text-zinc-400">
                                    Target Vault
                                </span>
                                <div className="mt-1.5 flex flex-wrap items-center gap-2">
                                    <Database className="h-4 w-4 shrink-0 text-violet-500 dark:text-violet-400" />
                                    <span className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">
                                        {vault.name}
                                    </span>
                                    <code className="rounded bg-zinc-200/80 px-1.5 py-0.5 font-mono text-[11px] text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300">
                                        {vault.slug}
                                    </code>
                                    {vault.kind && (
                                        <span className="rounded bg-violet-500/12 px-1.5 py-0.5 font-mono text-[10px] font-medium text-violet-700 uppercase dark:text-violet-300">
                                            {vault.kind}
                                        </span>
                                    )}
                                </div>
                            </div>
                        )}

                        <div className="border-t border-zinc-200 pt-3 dark:border-zinc-800">
                            <span className="text-[11px] font-medium tracking-wide text-zinc-500 uppercase dark:text-zinc-400">
                                Requested Scope
                            </span>
                            <div className="mt-1.5 flex items-start gap-2.5">
                                <ShieldCheck className="mt-0.5 h-4 w-4 shrink-0 text-emerald-500" />
                                <div className="text-xs text-zinc-700 dark:text-zinc-300">
                                    <p className="font-medium">
                                        <code className="rounded bg-violet-500/12 px-1.5 py-0.5 font-mono text-[11px] text-violet-700 dark:text-violet-300">
                                            {scope}
                                        </code>{' '}
                                        Read, search, and update notes &amp; tasks via MCP tools
                                    </p>
                                    <p className="mt-1 text-[11px] text-zinc-500 dark:text-zinc-400">
                                        Target server: <code className="font-mono">{resource || mcp_endpoint}</code>
                                    </p>
                                </div>
                            </div>
                        </div>

                        <div className="border-t border-zinc-200 pt-3 dark:border-zinc-800">
                            <span className="text-[11px] font-medium tracking-wide text-zinc-500 uppercase dark:text-zinc-400">
                                Redirect Destination
                            </span>
                            <p className="mt-1 flex items-center gap-1.5 font-mono text-[11px] break-all text-zinc-600 dark:text-zinc-400">
                                <Globe className="h-3.5 w-3.5 shrink-0 text-zinc-400" />
                                <span>{redirect_uri}</span>
                            </p>
                        </div>
                    </div>

                    <div className="mt-6 flex flex-col-reverse gap-3 sm:flex-row sm:justify-end">
                        <button
                            type="button"
                            disabled={processing}
                            onClick={() => submitDecision('deny')}
                            className="inline-flex items-center justify-center gap-1.5 rounded-lg border border-zinc-200 px-4 py-2.5 text-sm font-medium text-zinc-700 transition hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
                        >
                            <X className="h-4 w-4" />
                            <span>{processing && pendingDecision === 'deny' ? 'Denying...' : 'Deny'}</span>
                        </button>
                        <button
                            type="button"
                            disabled={processing}
                            onClick={() => submitDecision('approve')}
                            className="inline-flex items-center justify-center gap-1.5 rounded-lg bg-violet-600 px-4 py-2.5 text-sm font-medium text-white transition hover:bg-violet-500 disabled:opacity-50"
                        >
                            <Check className="h-4 w-4" />
                            <span>
                                {processing && pendingDecision === 'approve' ? 'Authorizing...' : 'Allow Access'}
                            </span>
                        </button>
                    </div>
                </main>
            </div>
        </>
    );
}
