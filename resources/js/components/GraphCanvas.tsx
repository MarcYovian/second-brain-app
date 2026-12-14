import { router } from '@inertiajs/react';
import { RotateCcw } from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';

import { useCurrentVault, vaultPath } from '../lib/vaultRoutes';
import type { GraphEdge, GraphNode } from '../types';

interface GraphCanvasProps {
    nodes: GraphNode[];
    edges: GraphEdge[];
    searchQuery: string;
    selectedFolder: string;
}

interface SimNode extends GraphNode {
    x: number;
    y: number;
    vx: number;
    vy: number;
    radius: number;
    color: string;
}

const FOLDER_PALETTE = ['#a78bfa', '#34d399', '#38bdf8', '#fbbf24', '#f472b6', '#fb7185', '#2dd4bf', '#818cf8'];

function folderColor(folder: string, folderIndexMap: Map<string, number>): string {
    const key = folder || 'root';
    const idx = folderIndexMap.get(key) ?? 0;
    return FOLDER_PALETTE[idx % FOLDER_PALETTE.length];
}

export default function GraphCanvas({ nodes, edges, searchQuery, selectedFolder }: GraphCanvasProps) {
    const currentVault = useCurrentVault();
    const containerRef = useRef<HTMLDivElement>(null);
    const canvasRef = useRef<HTMLCanvasElement>(null);
    const [hoveredNode, setHoveredNode] = useState<SimNode | null>(null);
    const [tooltipPos, setTooltipPos] = useState<{ x: number; y: number }>({ x: 0, y: 0 });
    const [resetNonce, setResetNonce] = useState(0);

    const visibleNodes = useMemo(() => {
        if (!selectedFolder) {
            return nodes;
        }
        return nodes.filter((n) => n.folder === selectedFolder || n.folder.startsWith(`${selectedFolder}/`));
    }, [nodes, selectedFolder]);

    const visibleNodeIds = useMemo(() => new Set(visibleNodes.map((n) => n.id)), [visibleNodes]);

    const visibleEdges = useMemo(
        () => edges.filter((e) => visibleNodeIds.has(e.source) && visibleNodeIds.has(e.target)),
        [edges, visibleNodeIds],
    );

    const folderColorMap = useMemo(() => {
        const map = new Map<string, string>();
        const idxMap = new Map<string, number>();
        const uniqueFolders = Array.from(new Set(nodes.map((n) => n.folder || 'root'))).sort();
        uniqueFolders.forEach((folder, idx) => {
            idxMap.set(folder, idx);
            map.set(folder, folderColor(folder, idxMap));
        });
        return map;
    }, [nodes]);

    const searchLower = searchQuery.trim().toLowerCase();

    useEffect(() => {
        const canvas = canvasRef.current;
        const container = containerRef.current;
        if (!canvas || !container) {
            return;
        }
        const ctx = canvas.getContext('2d');
        if (!ctx) {
            return;
        }

        let width = container.clientWidth || 800;
        let height = container.clientHeight || 560;
        let dpr = window.devicePixelRatio || 1;

        function resizeCanvas() {
            if (!container || !canvas || !ctx) {
                return;
            }
            width = Math.max(300, container.clientWidth);
            height = Math.max(360, container.clientHeight);
            dpr = window.devicePixelRatio || 1;
            canvas.width = Math.floor(width * dpr);
            canvas.height = Math.floor(height * dpr);
            canvas.style.width = `${width}px`;
            canvas.style.height = `${height}px`;
        }

        resizeCanvas();
        const resizeObserver = new ResizeObserver(resizeCanvas);
        resizeObserver.observe(container);

        const simNodes: SimNode[] = visibleNodes.map((n, index) => {
            const angle = (index / Math.max(1, visibleNodes.length)) * Math.PI * 2;
            const spread = Math.min(width, height) * 0.28;
            return {
                ...n,
                x: Math.cos(angle) * spread + ((n.id * 37) % 40) - 20,
                y: Math.sin(angle) * spread + ((n.id * 53) % 40) - 20,
                vx: 0,
                vy: 0,
                radius: Math.min(14, 5 + Math.sqrt(Math.max(0, n.link_count)) * 2.2),
                color: folderColorMap.get(n.folder || 'root') ?? '#a78bfa',
            };
        });

        const nodeById = new Map<number, SimNode>();
        for (const sn of simNodes) {
            nodeById.set(sn.id, sn);
        }

        const neighborMap = new Map<number, Set<number>>();
        for (const edge of visibleEdges) {
            if (!neighborMap.has(edge.source)) {
                neighborMap.set(edge.source, new Set());
            }
            if (!neighborMap.has(edge.target)) {
                neighborMap.set(edge.target, new Set());
            }
            neighborMap.get(edge.source)?.add(edge.target);
            neighborMap.get(edge.target)?.add(edge.source);
        }

        let panX = 0;
        let panY = 0;
        let zoom = 1;
        let draggedNode: SimNode | null = null;
        let isPanning = false;
        let pointerDownX = 0;
        let pointerDownY = 0;
        let lastPointerX = 0;
        let lastPointerY = 0;
        let movedDist = 0;
        let activeHover: SimNode | null = null;
        let rafId = 0;

        function screenToWorld(sx: number, sy: number): { x: number; y: number } {
            return {
                x: (sx - width / 2 - panX) / zoom,
                y: (sy - height / 2 - panY) / zoom,
            };
        }

        function findNodeAt(sx: number, sy: number): SimNode | null {
            const world = screenToWorld(sx, sy);
            for (let i = simNodes.length - 1; i >= 0; i -= 1) {
                const node = simNodes[i];
                const dx = world.x - node.x;
                const dy = world.y - node.y;
                const hitRadius = node.radius + 6 / zoom;
                if (dx * dx + dy * dy <= hitRadius * hitRadius) {
                    return node;
                }
            }
            return null;
        }

        function onPointerDown(event: PointerEvent) {
            const rect = canvas!.getBoundingClientRect();
            const sx = event.clientX - rect.left;
            const sy = event.clientY - rect.top;
            pointerDownX = sx;
            pointerDownY = sy;
            lastPointerX = sx;
            lastPointerY = sy;
            movedDist = 0;

            const hit = findNodeAt(sx, sy);
            if (hit) {
                draggedNode = hit;
                canvas!.setPointerCapture(event.pointerId);
            } else {
                isPanning = true;
                canvas!.setPointerCapture(event.pointerId);
            }
        }

        function onPointerMove(event: PointerEvent) {
            const rect = canvas!.getBoundingClientRect();
            const sx = event.clientX - rect.left;
            const sy = event.clientY - rect.top;
            const dx = sx - lastPointerX;
            const dy = sy - lastPointerY;
            movedDist += Math.hypot(sx - pointerDownX, sy - pointerDownY);
            lastPointerX = sx;
            lastPointerY = sy;

            if (draggedNode) {
                const world = screenToWorld(sx, sy);
                draggedNode.x = world.x;
                draggedNode.y = world.y;
                draggedNode.vx = 0;
                draggedNode.vy = 0;
                return;
            }

            if (isPanning) {
                panX += dx;
                panY += dy;
                return;
            }

            const hit = findNodeAt(sx, sy);
            activeHover = hit;
            setHoveredNode(hit);
            setTooltipPos({ x: sx, y: sy });
            canvas!.style.cursor = hit ? 'pointer' : 'grab';
        }

        function onPointerUp(event: PointerEvent) {
            if (draggedNode && movedDist < 6) {
                router.visit(vaultPath(`/notes/${draggedNode.id}`, currentVault));
            }
            draggedNode = null;
            isPanning = false;
            if (canvas!.hasPointerCapture(event.pointerId)) {
                canvas!.releasePointerCapture(event.pointerId);
            }
        }

        function onWheel(event: WheelEvent) {
            event.preventDefault();
            const rect = canvas!.getBoundingClientRect();
            const sx = event.clientX - rect.left;
            const sy = event.clientY - rect.top;
            const before = screenToWorld(sx, sy);
            const factor = event.deltaY < 0 ? 1.12 : 0.89;
            zoom = Math.max(0.25, Math.min(3.5, zoom * factor));
            panX = sx - width / 2 - before.x * zoom;
            panY = sy - height / 2 - before.y * zoom;
        }

        canvas.addEventListener('pointerdown', onPointerDown);
        canvas.addEventListener('pointermove', onPointerMove);
        canvas.addEventListener('pointerup', onPointerUp);
        canvas.addEventListener('wheel', onWheel, { passive: false });

        function tick() {
            const count = simNodes.length;
            // Repulsion
            for (let i = 0; i < count; i += 1) {
                const a = simNodes[i];
                for (let j = i + 1; j < count; j += 1) {
                    const b = simNodes[j];
                    let dx = b.x - a.x;
                    let dy = b.y - a.y;
                    let distSq = dx * dx + dy * dy;
                    if (distSq < 1) {
                        dx = 0.5;
                        dy = 0.5;
                        distSq = 0.5;
                    }
                    const force = Math.min(6, 1800 / distSq);
                    const dist = Math.sqrt(distSq);
                    const fx = (dx / dist) * force;
                    const fy = (dy / dist) * force;
                    a.vx -= fx;
                    a.vy -= fy;
                    b.vx += fx;
                    b.vy += fy;
                }
            }

            // Edge springs
            for (const edge of visibleEdges) {
                const source = nodeById.get(edge.source);
                const target = nodeById.get(edge.target);
                if (!source || !target) {
                    continue;
                }
                const dx = target.x - source.x;
                const dy = target.y - source.y;
                const dist = Math.max(1, Math.sqrt(dx * dx + dy * dy));
                const ideal = 115;
                const force = (dist - ideal) * 0.018;
                const fx = (dx / dist) * force;
                const fy = (dy / dist) * force;
                source.vx += fx;
                source.vy += fy;
                target.vx -= fx;
                target.vy -= fy;
            }

            // Center gravity + integrate
            for (const node of simNodes) {
                if (node === draggedNode) {
                    continue;
                }
                node.vx += -node.x * 0.004;
                node.vy += -node.y * 0.004;
                node.vx *= 0.85;
                node.vy *= 0.85;
                node.x += node.vx;
                node.y += node.vy;
            }

            // Draw
            const isDark = document.documentElement.classList.contains('dark');
            ctx!.save();
            ctx!.setTransform(dpr, 0, 0, dpr, 0, 0);
            ctx!.clearRect(0, 0, width, height);

            ctx!.translate(width / 2 + panX, height / 2 + panY);
            ctx!.scale(zoom, zoom);

            const hoverNeighbors = activeHover ? neighborMap.get(activeHover.id) : undefined;

            // Edges
            for (const edge of visibleEdges) {
                const source = nodeById.get(edge.source);
                const target = nodeById.get(edge.target);
                if (!source || !target) {
                    continue;
                }
                const highlighted = activeHover && (activeHover.id === source.id || activeHover.id === target.id);
                ctx!.beginPath();
                ctx!.moveTo(source.x, source.y);
                ctx!.lineTo(target.x, target.y);
                if (highlighted) {
                    ctx!.strokeStyle = '#a78bfa';
                    ctx!.lineWidth = 1.8 / zoom;
                    ctx!.globalAlpha = 0.95;
                } else {
                    ctx!.strokeStyle = isDark ? '#3f3f46' : '#d4d4d8';
                    ctx!.lineWidth = 1 / zoom;
                    ctx!.globalAlpha = activeHover ? 0.2 : 0.65;
                }
                ctx!.stroke();
            }

            // Nodes
            for (const node of simNodes) {
                const matchesSearch =
                    !searchLower ||
                    node.title.toLowerCase().includes(searchLower) ||
                    node.path.toLowerCase().includes(searchLower);
                const isHovered = activeHover?.id === node.id;
                const isNeighbor = Boolean(activeHover && hoverNeighbors?.has(node.id));
                const dimmed = (activeHover && !isHovered && !isNeighbor) || (!matchesSearch && !isHovered);

                ctx!.globalAlpha = dimmed ? 0.22 : 1;
                ctx!.beginPath();
                ctx!.arc(node.x, node.y, node.radius, 0, Math.PI * 2);
                ctx!.fillStyle = node.color;
                ctx!.fill();

                if (isHovered || (searchLower && matchesSearch)) {
                    ctx!.lineWidth = 2.5 / zoom;
                    ctx!.strokeStyle = isDark ? '#f4f4f5' : '#18181b';
                    ctx!.stroke();
                }

                if (zoom > 0.65 || isHovered || isNeighbor || (searchLower && matchesSearch)) {
                    ctx!.font = `${Math.max(10, 11 / zoom)}px "Instrument Sans", sans-serif`;
                    ctx!.textAlign = 'center';
                    ctx!.fillStyle = isDark ? '#e4e4e7' : '#18181b';
                    ctx!.fillText(node.title, node.x, node.y + node.radius + 13 / zoom);
                }
            }

            ctx!.restore();
            rafId = window.requestAnimationFrame(tick);
        }

        rafId = window.requestAnimationFrame(tick);

        return () => {
            window.cancelAnimationFrame(rafId);
            resizeObserver.disconnect();
            canvas.removeEventListener('pointerdown', onPointerDown);
            canvas.removeEventListener('pointermove', onPointerMove);
            canvas.removeEventListener('pointerup', onPointerUp);
            canvas.removeEventListener('wheel', onWheel);
        };
    }, [visibleNodes, visibleEdges, folderColorMap, searchLower, resetNonce, currentVault]);

    const legendEntries = useMemo(() => Array.from(folderColorMap.entries()), [folderColorMap]);

    return (
        <div
            ref={containerRef}
            className="relative h-[560px] w-full overflow-hidden rounded-xl border border-zinc-200 bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-950"
        >
            <canvas ref={canvasRef} className="block h-full w-full touch-none" />

            <div className="absolute top-3 right-3 flex items-center gap-2">
                <button
                    type="button"
                    onClick={() => setResetNonce((n) => n + 1)}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-200 bg-white/90 px-2.5 py-1.5 text-xs font-medium text-zinc-700 shadow-xs backdrop-blur-xs hover:bg-white dark:border-zinc-800 dark:bg-zinc-900/90 dark:text-zinc-200 dark:hover:bg-zinc-900"
                >
                    <RotateCcw className="h-3.5 w-3.5" />
                    <span>Reset View</span>
                </button>
            </div>

            {legendEntries.length > 0 && (
                <div className="absolute bottom-3 left-3 flex max-w-md flex-wrap gap-2 rounded-lg border border-zinc-200 bg-white/90 px-3 py-2 text-[11px] backdrop-blur-xs dark:border-zinc-800 dark:bg-zinc-900/90">
                    {legendEntries.map(([folder, color]) => (
                        <span
                            key={folder}
                            className="inline-flex items-center gap-1.5 text-zinc-700 dark:text-zinc-300"
                        >
                            <span className="h-2.5 w-2.5 rounded-full" style={{ backgroundColor: color }} />
                            <span className="font-mono">{folder}</span>
                        </span>
                    ))}
                </div>
            )}

            {hoveredNode && (
                <div
                    className="pointer-events-none absolute z-20 max-w-xs rounded-lg border border-zinc-200 bg-white/95 px-3 py-2 text-xs shadow-lg dark:border-zinc-700 dark:bg-zinc-900/95"
                    style={{
                        left: Math.min(tooltipPos.x + 14, (containerRef.current?.clientWidth ?? 600) - 220),
                        top: Math.max(10, tooltipPos.y - 12),
                    }}
                >
                    <div className="font-semibold text-zinc-900 dark:text-zinc-100">{hoveredNode.title}</div>
                    <div className="mt-0.5 truncate font-mono text-[11px] text-zinc-500 dark:text-zinc-400">
                        {hoveredNode.path}
                    </div>
                    <div className="mt-1 text-[11px] text-violet-600 dark:text-violet-400">
                        {hoveredNode.link_count} link{hoveredNode.link_count === 1 ? '' : 's'} - click to open
                    </div>
                </div>
            )}
        </div>
    );
}
