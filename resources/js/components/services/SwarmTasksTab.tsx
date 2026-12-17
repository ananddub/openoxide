import { router } from '@inertiajs/react';
import { History, Loader2, ScrollText, Terminal } from 'lucide-react';
import { useCallback, useEffect, useMemo, useState } from 'react';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { ConfirmDialog, SectionHeader } from '../ListKit';
import { ServerTerminalModal } from '../lazy';
import { terminalTarget } from '../shared/compose';
import { Button } from '../ui/button';
import { DataTable, Td, Th, Tr } from '../ui/table';
import { ListEmpty } from './SettingsSheet';
import { loadSwarmTasks, rollbackSwarm, type SwarmTask, taskSlot } from './swarm/api';
import type { ServerItem, ServiceDetail } from './types';

const POLL_MS = 5000;

function tone(task: SwarmTask) {
    const state = task.current_state.toLowerCase();
    if (state.startsWith('running')) return 'bg-emerald-500/10 text-emerald-600 dark:text-emerald-400';
    if (state.startsWith('failed') || state.startsWith('rejected') || task.error)
        return 'bg-red-500/10 text-red-600 dark:text-red-400';
    return 'bg-amber-500/10 text-amber-600 dark:text-amber-400';
}

interface SwarmTasksTabProps {
    service: ServiceDetail;
    servers: ServerItem[];
}

/** Where each replica runs, with a shell and logs per task and Docker's one-step rollback. */
export function SwarmTasksTab({ service, servers }: SwarmTasksTabProps) {
    const [tasks, setTasks] = useState<SwarmTask[] | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [confirming, setConfirming] = useState(false);
    const [rollingBack, setRollingBack] = useState(false);
    const [shellTask, setShellTask] = useState<SwarmTask | null>(null);
    const server = useMemo(() => servers.find((s) => s.id === service.server_id) ?? null, [servers, service.server_id]);

    const refresh = useCallback(async () => {
        const result = await loadSwarmTasks(service.id);
        if (result.ok) {
            setTasks(result.data.filter((task) => task.desired_state.toLowerCase() === 'running'));
            setError(null);
        } else {
            setError(result.message);
        }
    }, [service.id]);

    useEffect(() => {
        void refresh();
        const timer = setInterval(() => void refresh(), POLL_MS);
        return () => clearInterval(timer);
    }, [refresh]);

    const rollback = async () => {
        setConfirming(false);
        setRollingBack(true);
        const result = await rollbackSwarm(service.id);
        setRollingBack(false);
        if (!result.ok) toast.error(result.message);
        else toast.success(result.data.converged ? 'Rolled back to the previous version.' : 'Rollback started.');
        void refresh();
    };

    // The shell opens on the clicked replica first, with the other running ones offered beside it.
    const shellTarget = () => {
        const runnable = (tasks ?? []).filter((task) => task.server_id);
        const sorted = [...runnable].sort((a, b) => Number(b.id === shellTask?.id) - Number(a.id === shellTask?.id));
        return {
            ...terminalTarget(service),
            swarmTasks: sorted.map((task) => ({ id: task.id, label: `${taskSlot(task)} · ${task.node}` })),
        };
    };

    return (
        <div className="flex min-h-0 w-full flex-1 flex-col gap-4" data-testid="swarm-tasks">
            <SectionHeader
                title="Swarm tasks"
                description="Where each replica of this service runs."
                action={
                    <Button
                        type="button"
                        size="sm"
                        variant="outline"
                        className="h-8 gap-1.5 text-xs"
                        disabled={rollingBack}
                        onClick={() => setConfirming(true)}
                    >
                        {rollingBack ? <Loader2 className="size-3.5 animate-spin" /> : <History className="size-3.5" />}
                        Rollback (Swarm)
                    </Button>
                }
            />
            {error ? (
                <ListEmpty icon={ScrollText} title="Tasks unavailable" description={error} />
            ) : tasks === null ? (
                <p className="flex items-center gap-2 text-xs text-muted-foreground">
                    <Loader2 className="size-3.5 animate-spin" /> Reading tasks…
                </p>
            ) : tasks.length === 0 ? (
                <ListEmpty
                    icon={ScrollText}
                    title="No task is scheduled"
                    description="Deploy the service to start one."
                />
            ) : (
                <DataTable
                    storageKey="service-swarm-tasks"
                    head={
                        <>
                            <Th first width={170}>
                                Task
                            </Th>
                            <Th width={160}>Node</Th>
                            <Th width={130}>State</Th>
                            <Th width={320}>Image / Error</Th>
                            <Th width={110} align="right">
                                Actions
                            </Th>
                        </>
                    }
                >
                    {tasks.map((task) => (
                        <Tr key={task.id}>
                            <Td first mono>
                                {task.name.split('_').slice(1).join('_')}
                            </Td>
                            <Td mono>{task.node}</Td>
                            <Td>
                                <span
                                    className={cn('rounded-full px-2 py-0.5 text-xs', tone(task))}
                                    title={task.error || undefined}
                                >
                                    {task.current_state}
                                </span>
                            </Td>
                            <Td mono muted>
                                <span className={cn('truncate', task.error && 'text-destructive')}>
                                    {task.error || task.image}
                                </span>
                            </Td>
                            <Td align="right">
                                <div className="flex justify-end gap-1">
                                    <Button
                                        type="button"
                                        size="icon"
                                        variant="ghost"
                                        className="size-7"
                                        aria-label={`Open a shell in ${task.name}`}
                                        title={
                                            task.server_id
                                                ? 'Open shell'
                                                : `Add node ${task.node} as a server to open a shell`
                                        }
                                        disabled={
                                            !task.server_id || !task.current_state.toLowerCase().startsWith('running')
                                        }
                                        onClick={() => setShellTask(task)}
                                    >
                                        <Terminal className="size-3.5" />
                                    </Button>
                                    <Button
                                        type="button"
                                        size="icon"
                                        variant="ghost"
                                        className="size-7"
                                        aria-label={`Logs of ${task.name}`}
                                        title="Logs"
                                        onClick={() => router.visit(`/services/${service.id}?tab=logs`)}
                                    >
                                        <ScrollText className="size-3.5" />
                                    </Button>
                                </div>
                            </Td>
                        </Tr>
                    ))}
                </DataTable>
            )}
            <ServerTerminalModal
                server={shellTask ? server : null}
                container={shellTask ? shellTarget() : undefined}
                onClose={() => setShellTask(null)}
            />
            <ConfirmDialog
                open={confirming}
                onClose={() => setConfirming(false)}
                onConfirm={() => void rollback()}
                title="Roll back to the previous Swarm spec?"
                description="Docker restores the version of this service from before its last update, one step back. Use a deployment rollback to go further."
                confirmLabel="Roll back"
            />
        </div>
    );
}
