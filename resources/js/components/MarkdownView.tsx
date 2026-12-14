import { router } from '@inertiajs/react';
import DOMPurify from 'dompurify';
import { marked } from 'marked';
import { useMemo } from 'react';

import { useCurrentVault, vaultPath } from '../lib/vaultRoutes';
import type { NoteMapItem, VaultSummary } from '../types';

interface MarkdownViewProps {
    content: string;
    frontmatter?: Record<string, unknown>;
    noteMap?: NoteMapItem[];
    showFrontmatter?: boolean;
}

function escapeHtml(value: string): string {
    return value
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');
}

function stripFrontmatterBlock(raw: string): { body: string; fallbackMeta: Record<string, string> } {
    const normalized = raw.replace(/\r\n/g, '\n');
    if (!normalized.startsWith('---\n')) {
        return { body: normalized, fallbackMeta: {} };
    }
    const endIdx = normalized.indexOf('\n---\n', 4);
    if (endIdx === -1) {
        if (normalized.endsWith('\n---')) {
            return { body: '', fallbackMeta: {} };
        }
        return { body: normalized, fallbackMeta: {} };
    }
    const yamlSlice = normalized.slice(4, endIdx);
    const body = normalized.slice(endIdx + 5);
    const fallbackMeta: Record<string, string> = {};
    for (const line of yamlSlice.split('\n')) {
        const sep = line.indexOf(':');
        if (sep > 0) {
            const key = line.slice(0, sep).trim();
            const val = line.slice(sep + 1).trim();
            if (key && val) {
                fallbackMeta[key] = val;
            }
        }
    }
    return { body, fallbackMeta };
}

function resolveWikilinkTarget(target: string, noteMap: NoteMapItem[]): NoteMapItem | undefined {
    const clean = target.split('#')[0].trim();
    if (!clean) {
        return undefined;
    }
    const lower = clean.toLowerCase();
    const withMd = lower.endsWith('.md') ? lower : `${lower}.md`;

    return (
        noteMap.find((n) => n.path.toLowerCase() === lower || n.path.toLowerCase() === withMd) ??
        noteMap.find((n) => {
            const base = n.path.split('/').pop()?.toLowerCase() ?? '';
            return base === lower || base === withMd || n.title.toLowerCase() === lower;
        })
    );
}

function preprocessObsidianSyntax(markdown: string, noteMap: NoteMapItem[], currentVault: VaultSummary | null): string {
    // Split out fenced code blocks and inline code spans so we do not rewrite inside code.
    const segments = markdown.split(/(```[\s\S]*?```|`[^`\n]+`)/g);
    return segments
        .map((segment, index) => {
            if (index % 2 === 1) {
                return segment;
            }

            // Replace [[target|alias]] or [[target]]
            const withLinks = segment.replace(/\[\[([^\]\n]+)\]\]/g, (_match, inner: string) => {
                const pipeIdx = inner.indexOf('|');
                const rawTarget = pipeIdx === -1 ? inner : inner.slice(0, pipeIdx);
                const rawAlias = pipeIdx === -1 ? inner : inner.slice(pipeIdx + 1);
                const label = escapeHtml((rawAlias || rawTarget).trim());
                const resolved = resolveWikilinkTarget(rawTarget, noteMap);
                if (resolved) {
                    const href = vaultPath(`/notes/${resolved.id}`, currentVault);
                    return `<a href="${href}" data-inertia-note-id="${resolved.id}" class="sb-wikilink">${label}</a>`;
                }
                return `<span class="sb-wikilink-unresolved" title="Unresolved note: ${escapeHtml(rawTarget.trim())}">${label}</span>`;
            });

            // Highlight inline #tags (not headings at start of line with space, and not hex colors inside words)
            return withLinks.replace(/(^|[\s(])#([a-zA-Z][a-zA-Z0-9_-]{0,48})/g, (_m, prefix: string, tag: string) => {
                const tagHref = vaultPath(`/notes?tag=${encodeURIComponent(tag)}`, currentVault);
                return `${prefix}<a href="${tagHref}" data-inertia-tag="${escapeHtml(tag)}" class="sb-inline-tag">#${escapeHtml(tag)}</a>`;
            });
        })
        .join('');
}

function formatFrontmatterValue(value: unknown): string {
    if (Array.isArray(value)) {
        return value.map((v) => formatFrontmatterValue(v)).join(', ');
    }
    if (value === null || value === undefined) {
        return '';
    }
    if (typeof value === 'string' || typeof value === 'number' || typeof value === 'boolean') {
        return String(value);
    }
    return JSON.stringify(value);
}

export default function MarkdownView({
    content,
    frontmatter,
    noteMap = [],
    showFrontmatter = true,
}: MarkdownViewProps) {
    const currentVault = useCurrentVault();
    const { sanitizedHtml, metadataEntries } = useMemo(() => {
        const { body, fallbackMeta } = stripFrontmatterBlock(content);
        const preprocessed = preprocessObsidianSyntax(body, noteMap, currentVault);
        const rawHtml = marked.parse(preprocessed, { async: false, gfm: true });
        const cleanHtml = DOMPurify.sanitize(rawHtml, {
            USE_PROFILES: { html: true },
            ADD_ATTR: ['data-inertia-note-id', 'data-inertia-tag', 'target', 'rel'],
        });

        const sourceMeta = frontmatter && Object.keys(frontmatter).length > 0 ? frontmatter : fallbackMeta;
        const entries = Object.entries(sourceMeta).filter(([, val]) => {
            if (val === null || val === undefined || val === '') {
                return false;
            }
            if (Array.isArray(val) && val.length === 0) {
                return false;
            }
            return true;
        });

        return { sanitizedHtml: cleanHtml, metadataEntries: entries };
    }, [content, frontmatter, noteMap, currentVault]);

    function handleClick(event: React.MouseEvent<HTMLDivElement>) {
        const target = event.target as HTMLElement | null;
        if (!target) {
            return;
        }
        const anchor = target.closest('a');
        if (!anchor) {
            return;
        }
        const noteId = anchor.getAttribute('data-inertia-note-id');
        if (noteId) {
            event.preventDefault();
            router.visit(vaultPath(`/notes/${noteId}`, currentVault));
            return;
        }
        const tag = anchor.getAttribute('data-inertia-tag');
        if (tag) {
            event.preventDefault();
            router.visit(vaultPath(`/notes?tag=${encodeURIComponent(tag)}`, currentVault));
        }
    }

    return (
        <div>
            {showFrontmatter && metadataEntries.length > 0 && (
                <div className="mb-5 flex flex-wrap gap-2 rounded-lg border border-zinc-200 bg-zinc-50 p-3 dark:border-zinc-800 dark:bg-zinc-900/70">
                    {metadataEntries.map(([key, val]) => (
                        <div
                            key={key}
                            className="inline-flex items-center gap-1.5 rounded-md border border-zinc-200 bg-white px-2.5 py-1 text-xs dark:border-zinc-800 dark:bg-zinc-950"
                        >
                            <span className="font-medium text-zinc-500 dark:text-zinc-400">{key}:</span>
                            <span className="font-mono text-zinc-800 dark:text-zinc-200">
                                {formatFrontmatterValue(val)}
                            </span>
                        </div>
                    ))}
                </div>
            )}

            <div
                className="sb-markdown text-zinc-800 dark:text-zinc-200"
                onClick={handleClick}
                dangerouslySetInnerHTML={{ __html: sanitizedHtml }}
            />
        </div>
    );
}
