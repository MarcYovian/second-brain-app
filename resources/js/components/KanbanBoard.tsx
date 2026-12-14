import { Link, router } from '@inertiajs/react';
import { ArrowLeft, ArrowRight, Calendar, FileText } from 'lucide-react';
import { useState } from 'react';

import { useCurrentVault, vaultPath } from '../lib/vaultRoutes';
import type { BoardTask, TaskPriority, TaskStatus } from '../types';

interface KanbanBoardProps {
    tasks: BoardTask[];
}

const COLUMNS: Array<{ status: TaskStatus; title: string; accent: string }> = [
    { status: 'todo', title: 'Todo', accent: 'bg-zinc-400' },
    { status: 'in_progress', title: 'In Progress', accent: 'bg-amber-400' },
    { status: 'done', title: 'Done', accent: 'bg-emerald-400' },
];

const NEXT_STATUS: Record<TaskStatus, TaskStatus | null> = {
    todo: 'in_progress',
    in_progress: 'done',
    done: null,
};

const PREV_STATUS: Record<TaskStatus, TaskStatus | null> = {
    todo: null,
    in_progress: 'todo',
    done: 'in_progress',
};

function priorityClass(priority: TaskPriority): string {
    switch (priority) {
        case 'high':
            return 'bg-rose-500/15 text-rose-600 dark:text-rose-300 border-rose-500/30';
        case 'medium':
            return 'bg-amber-500/15 text-amber-700 dark:text-amber-300 border-amber-500/30';
        case 'low':
            return 'bg-zinc-500/15 text-zinc-600 dark:text-zinc-300 border-zinc-500/30';
    }
}

export default function KanbanBoard({ tasks }: KanbanBoardProps) {
    const currentVault = useCurrentVault();
    const [draggedTaskId, setDraggedTaskId] = useState<number | null>(null);
    const [dropTarget, setDropTarget] = useState<TaskStatus | null>(null);
    const [updatingId, setUpdatingId] = useState<number | null>(null);

    function moveTask(taskId: number, status: TaskStatus) {
        setUpdatingId(taskId);
        router.put(
            vaultPath(`/tasks/${taskId}`, currentVault),
            { status },
            {
                preserveScroll: true,
                onFinish: () => setUpdatingId(null),
            },
        );
    }

    return (
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-3">
            {COLUMNS.map((col) => {
                const colTasks = tasks.filter((t) => t.status === col.status);
                const isOver = dropTarget === col.status;

                return (
                    <section
                        key={col.status}
                        onDragOver={(event) => {
                            event.preventDefault();
                            if (dropTarget !== col.status) {
                                setDropTarget(col.status);
                            }
                        }}
                        onDragLeave={() => {
                            if (dropTarget === col.status) {
                                setDropTarget(null);
                            }
                        }}
                        onDrop={(event) => {
                            event.preventDefault();
                            setDropTarget(null);
                            const idFromTransfer = Number(event.dataTransfer.getData('text/plain'));
                            const targetId = draggedTaskId ?? (Number.isFinite(idFromTransfer) ? idFromTransfer : null);
                            setDraggedTaskId(null);
                            if (!targetId) {
                                return;
                            }
                            const existing = tasks.find((t) => t.id === targetId);
                            if (existing && existing.status !== col.status) {
                                moveTask(targetId, col.status);
                            }
                        }}
                        className={`flex min-h-[420px] flex-col rounded-xl border p-3.5 transition ${
                            isOver
                                ? 'border-violet-500 bg-violet-500/5'
                                : 'border-zinc-200 bg-zinc-100/60 dark:border-zinc-800 dark:bg-zinc-900/50'
                        }`}
                    >
                        <header className="mb-3 flex items-center justify-between px-1">
                            <div className="flex items-center gap-2">
                                <span className={`h-2.5 w-2.5 rounded-full ${col.accent}`} />
                                <h2 className="text-sm font-semibold text-zinc-900 dark:text-zinc-100">{col.title}</h2>
                            </div>
                            <span className="rounded-full bg-zinc-200 px-2 py-0.5 text-xs font-medium text-zinc-700 dark:bg-zinc-800 dark:text-zinc-300">
                                {colTasks.length}
                            </span>
                        </header>

                        <div className="flex-1 space-y-2.5">
                            {colTasks.length === 0 ? (
                                <div className="rounded-lg border border-dashed border-zinc-300 px-3 py-8 text-center text-xs text-zinc-500 dark:border-zinc-800 dark:text-zinc-500">
                                    Drop tasks here
                                </div>
                            ) : (
                                colTasks.map((task) => {
                                    const prevStatus = PREV_STATUS[task.status];
                                    const nextStatus = NEXT_STATUS[task.status];
                                    const busy = updatingId === task.id;

                                    return (
                                        <article
                                            key={task.id}
                                            draggable={!busy}
                                            onDragStart={(event) => {
                                                setDraggedTaskId(task.id);
                                                event.dataTransfer.setData('text/plain', String(task.id));
                                            }}
                                            onDragEnd={() => {
                                                setDraggedTaskId(null);
                                                setDropTarget(null);
                                            }}
                                            className={`cursor-grab rounded-lg border border-zinc-200 bg-white p-3 shadow-xs transition hover:border-zinc-300 active:cursor-grabbing dark:border-zinc-800 dark:bg-zinc-950 dark:hover:border-zinc-700 ${
                                                busy ? 'opacity-60' : ''
                                            }`}
                                        >
                                            <div className="flex items-start justify-between gap-2">
                                                <p className="text-sm font-medium text-zinc-900 dark:text-zinc-100">
                                                    {task.text}
                                                </p>
                                            </div>

                                            <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
                                                <span
                                                    className={`rounded border px-1.5 py-0.5 text-[10px] font-semibold uppercase ${priorityClass(task.priority)}`}
                                                >
                                                    {task.priority}
                                                </span>

                                                {task.due_on && (
                                                    <span className="inline-flex items-center gap-1 rounded border border-zinc-200 bg-zinc-50 px-1.5 py-0.5 font-mono text-[10px] text-zinc-600 dark:border-zinc-800 dark:bg-zinc-900 dark:text-zinc-400">
                                                        <Calendar className="h-2.5 w-2.5" />
                                                        <span>{task.due_on}</span>
                                                    </span>
                                                )}
                                            </div>

                                            <div className="mt-3 flex items-center justify-between gap-2 border-t border-zinc-100 pt-2 dark:border-zinc-900">
                                                <Link
                                                    href={vaultPath(`/notes/${task.note_id}`, currentVault)}
                                                    className="inline-flex min-w-0 items-center gap-1 text-[11px] text-zinc-500 hover:text-violet-600 dark:text-zinc-400 dark:hover:text-violet-400"
                                                    title={`${task.note_path}:${task.line}`}
                                                >
                                                    <FileText className="h-3 w-3 shrink-0" />
                                                    <span className="truncate">{task.note_title}</span>
                                                    <span className="shrink-0 font-mono text-[10px] text-zinc-400">
                                                        :{task.line}
                                                    </span>
                                                </Link>

                                                <div className="flex shrink-0 items-center gap-1">
                                                    {prevStatus && (
                                                        <button
                                                            type="button"
                                                            disabled={busy}
                                                            onClick={() => moveTask(task.id, prevStatus)}
                                                            className="rounded border border-zinc-200 p-1 text-zinc-500 hover:bg-zinc-100 hover:text-zinc-900 disabled:opacity-40 dark:border-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
                                                            title={`Move to ${prevStatus.replace('_', ' ')}`}
                                                            aria-label={`Move task back to ${prevStatus}`}
                                                        >
                                                            <ArrowLeft className="h-3 w-3" />
                                                        </button>
                                                    )}
                                                    {nextStatus && (
                                                        <button
                                                            type="button"
                                                            disabled={busy}
                                                            onClick={() => moveTask(task.id, nextStatus)}
                                                            className="rounded border border-zinc-200 p-1 text-zinc-500 hover:bg-zinc-100 hover:text-zinc-900 disabled:opacity-40 dark:border-zinc-800 dark:text-zinc-400 dark:hover:bg-zinc-800 dark:hover:text-zinc-100"
                                                            title={`Move to ${nextStatus.replace('_', ' ')}`}
                                                            aria-label={`Move task forward to ${nextStatus}`}
                                                        >
                                                            <ArrowRight className="h-3 w-3" />
                                                        </button>
                                                    )}
                                                </div>
                                            </div>
                                        </article>
                                    );
                                })
                            )}
                        </div>
                    </section>
                );
            })}
        </div>
    );
}
