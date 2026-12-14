import { usePage } from '@inertiajs/react';

import type { SharedProps, VaultSummary } from '../types';

/**
 * Prefix an internal vault-scoped path with `/v/<slug>` when `vault` is present.
 */
export function vaultPath(path: string, vault?: VaultSummary | null): string {
    const normalized = path.startsWith('/') ? path : `/${path}`;
    if (vault) {
        if (normalized === '/') {
            return `/v/${vault.slug}/dashboard`;
        }
        return `/v/${vault.slug}${normalized}`;
    }
    if (normalized === '/dashboard') {
        return '/';
    }
    return normalized;
}

/**
 * Return the active vault from Inertia shared props, or null on global routes.
 */
export function useCurrentVault(): VaultSummary | null {
    const page = usePage<SharedProps>();
    return page.props.currentVault ?? null;
}

/**
 * Strip query string and leading `/v/<slug>` prefix for active nav matching.
 */
export function stripVaultPrefix(urlPath: string): string {
    const clean = urlPath.split('?')[0] ?? '/';
    const stripped = clean.replace(/^\/v\/[^/]+/, '');
    return stripped || '/';
}
