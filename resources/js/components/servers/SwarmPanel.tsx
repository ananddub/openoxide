import { useHttp } from '@inertiajs/react';
import {
    Check,
    Copy,
    Crown,
    KeyRound,
    Loader2,
    LogIn,
    Network,
    Pause,
    Play,
    RefreshCw,
    SlidersHorizontal,
    Trash2,
    UserCog,
} from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useState } from 'react';
import { copyText } from '../../lib/clipboard';
import { errorMessage } from '../../lib/errorMessage';
import { toast } from '../../lib/toast';
import { ConfirmDialog } from '../ListKit';
import { Button } from '../ui/button';
import { DropdownMenuItem } from '../ui/dropdown';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { StatusBadge } from '../ui/table';
import { RowMenu } from '../ListKit';
import { JoinSwarmSheet } from './JoinSwarmSheet';
import { NodeSheet } from './NodeSheet';
import type { NodeChange, SwarmManagerServer, SwarmNode, SwarmOverview } from './swarmTypes';

export type { SwarmNode, SwarmOverview, SwarmStatus } from './swarmTypes';

interface JoinCommands {
    worker_token: string;
    manager_token: string;
    worker_command: string;
    manager_command: string;
}

type Pending =
    | { kind: 'init' }
    | { kind: 'leave' }
    | { kind: 'forceLeave' }
    | { kind: 'remove'; node: SwarmNode }
    | { kind: 'drain'; node: SwarmNode }
    | { kind: 'demote'; node: SwarmNode };

const AVAILABILITY_TONE = { active: 'success', pause: 'warning', drain: 'info' } as const;

function Section({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
    return (
        <section className="overflow-hidden rounded-lg border border-border bg-card">
            <div className="flex items-center justify-between gap-2 border-b border-border bg-muted/40 px-4 py-2.5">
                <h3 className="text-xs font-medium text-foreground">{title}</h3>
                {action}
            </div>
            {children}
        </section>
    );
}

function CopyLine({ label, value }: { label: string; value: string }) {
    const [copied, setCopied] = useState(false);

    const copy = async () => {
        if (!(await copyText(value))) return;
        setCopied(true);
        setTimeout(() => setCopied(false), 1500);
    };

    return (
        <div className="space-y-1.5 px-4 py-3">
            <div className="flex items-center justify-between gap-2">
                <span className="text-xs text-muted-foreground">{label}</span>
                <Button type="button" size="xs" variant="ghost" onClick={copy} aria-label={`Copy ${label}`}>
                    {copied ? <Check className="size-3" /> : <Copy className="size-3" />}
                    {copied ? 'Copied' : 'Copy'}
                </Button>
            </div>
            <code className="block rounded-md border border-border bg-background px-3 py-2 font-mono text-[11px] leading-relaxed break-all text-foreground">
                {value}
            </code>
        </div>
    );
}

function JoinTokens({ server, enabled }: { server: number; enabled: boolean }) {
    const http = useHttp<Record<string, never>, JoinCommands>({});
    const [commands, setCommands] = useState<JoinCommands | null>(null);

    useEffect(() => setCommands(null), [server, enabled]);

    const reveal = () =>
        http
            .get(`/servers/${server}/swarm/join-tokens`, {
                onSuccess: (response: unknown) => setCommands(response as JoinCommands),
                onHttpException: (response) => {
                    toast.error(errorMessage(response.data) ?? 'Could not read the tokens.');
                },
            })
            .catch(() => undefined);

    return (
        <Section
            title="Join tokens"
            action={
                enabled &&
                !commands && (
                    <Button type="button" size="xs" variant="outline" disabled={http.processing} onClick={reveal}>
                        {http.processing ? (
                            <Loader2 className="size-3 animate-spin" />
                        ) : (
                            <KeyRound className="size-3" />
                        )}
                        Show commands
                    </Button>
                )
            }
        >
            {commands ? (
                <div className="divide-y divide-border">
                    <CopyLine label="Add a worker (run on the new server)" value={commands.worker_command} />
                    <CopyLine label="Add a manager (run on the new server)" value={commands.manager_command} />
                </div>
            ) : (
                <p className="px-4 py-3 text-xs text-muted-foreground">
                    {enabled
                        ? 'Tokens grant cluster membership, so they stay hidden until you ask for them.'
                        : 'Join tokens are available from a Swarm manager.'}
                </p>
            )}
        </Section>
    );
}

function Nodes({
    nodes,
    busy,
    lastManager,
    onUpdate,
    onAsk,
    onManage,
}: {
    nodes: SwarmNode[];
    busy: string | null;
    lastManager: boolean;
    onUpdate: (node: SwarmNode, change: NodeChange) => void;
    onAsk: (pending: Pending) => void;
    onManage: (node: SwarmNode) => void;
}) {
    return (
        <Section title={`Nodes (${nodes.length})`}>
            {nodes.length === 0 ? (
                <p className="px-4 py-3 text-xs text-muted-foreground">No nodes reported.</p>
            ) : (
                <ul className="divide-y divide-border">
                    {nodes.map((node) => (
                        <li key={node.id} className="flex items-start justify-between gap-3 px-4 py-3">
                            <div className="min-w-0 space-y-1.5">
                                <div className="flex flex-wrap items-center gap-1.5">
                                    <span className="truncate text-sm font-medium text-foreground">
                                        {node.hostname || node.id}
                                    </span>
                                    {node.current && <StatusBadge tone="neutral">this server</StatusBadge>}
                                    <StatusBadge tone={node.role === 'manager' ? 'info' : 'neutral'}>
                                        {node.leader && <Crown className="size-3" />}
                                        {node.leader ? 'leader' : node.role}
                                    </StatusBadge>
                                    <StatusBadge tone={AVAILABILITY_TONE[node.availability] ?? 'neutral'}>
                                        {node.availability}
                                    </StatusBadge>
                                    <StatusBadge tone={node.status === 'ready' ? 'success' : 'danger'}>
                                        {node.status || 'unknown'}
                                    </StatusBadge>
                                </div>
                                <p className="font-mono text-[11px] text-muted-foreground">
                                    {[
                                        node.addr,
                                        node.engine_version && `Docker ${node.engine_version}`,
                                        node.id.slice(0, 12),
                                    ]
                                        .filter(Boolean)
                                        .join(' · ')}
                                </p>
                                {Object.keys(node.labels).length > 0 && (
                                    <p className="font-mono text-[11px] break-all text-muted-foreground">
                                        {Object.entries(node.labels)
                                            .map(([key, value]) => `${key}=${value}`)
                                            .join('  ')}
                                    </p>
                                )}
                            </div>
                            {busy === node.id ? (
                                <Loader2 className="mt-1 size-4 shrink-0 animate-spin text-muted-foreground" />
                            ) : (
                                <RowMenu label={node.hostname || node.id}>
                                    <DropdownMenuItem className="gap-2 text-xs" onClick={() => onManage(node)}>
                                        <SlidersHorizontal className="size-3.5" /> Manage
                                    </DropdownMenuItem>
                                    {node.availability !== 'active' && (
                                        <DropdownMenuItem
                                            className="gap-2 text-xs"
                                            onClick={() => onUpdate(node, { availability: 'active' })}
                                        >
                                            <Play className="size-3.5" /> Activate
                                        </DropdownMenuItem>
                                    )}
                                    {node.availability !== 'pause' && (
                                        <DropdownMenuItem
                                            className="gap-2 text-xs"
                                            onClick={() => onUpdate(node, { availability: 'pause' })}
                                        >
                                            <Pause className="size-3.5" /> Pause
                                        </DropdownMenuItem>
                                    )}
                                    {node.availability !== 'drain' && (
                                        <DropdownMenuItem
                                            className="gap-2 text-xs"
                                            onClick={() => onAsk({ kind: 'drain', node })}
                                        >
                                            <Network className="size-3.5" /> Drain
                                        </DropdownMenuItem>
                                    )}
                                    {node.role === 'worker' ? (
                                        <DropdownMenuItem
                                            className="gap-2 text-xs"
                                            onClick={() => onUpdate(node, { role: 'manager' })}
                                        >
                                            <UserCog className="size-3.5" /> Promote to manager
                                        </DropdownMenuItem>
                                    ) : (
                                        <DropdownMenuItem
                                            className="gap-2 text-xs"
                                            disabled={lastManager}
                                            onClick={() => onAsk({ kind: 'demote', node })}
                                        >
                                            <UserCog className="size-3.5" />{' '}
                                            {lastManager ? 'Last manager' : 'Demote to worker'}
                                        </DropdownMenuItem>
                                    )}
                                    {!node.current && (
                                        <DropdownMenuItem
                                            className="gap-2 text-xs text-destructive"
                                            onClick={() => onAsk({ kind: 'remove', node })}
                                        >
                                            <Trash2 className="size-3.5" /> Remove node
                                        </DropdownMenuItem>
                                    )}
                                </RowMenu>
                            )}
                        </li>
                    ))}
                </ul>
            )}
        </Section>
    );
}

const COPY: Record<Pending['kind'], { title: string; label: string; description: (p: Pending) => string }> = {
    init: {
        title: 'Initialize Swarm',
        label: 'Initialize',
        description: () =>
            'This turns the server into the first manager of a new Swarm and creates the shared overlay network. Existing containers keep running.',
    },
    leave: {
        title: 'Leave Swarm',
        label: 'Leave Swarm',
        description: () =>
            'The server leaves the cluster and its Swarm services stop. On the last manager this dissolves the whole Swarm.',
    },
    forceLeave: {
        title: 'Leave and dissolve the Swarm',
        label: 'Leave anyway',
        description: () =>
            'This is the last manager and Swarm stacks are still running. Leaving dissolves the cluster and stops every one of them.',
    },
    remove: {
        title: 'Remove node',
        label: 'Remove',
        description: (p) =>
            `Remove "${p.kind === 'remove' ? p.node.hostname : ''}" from the cluster. A node that is still running must leave on its own first.`,
    },
    drain: {
        title: 'Drain node',
        label: 'Drain',
        description: (p) =>
            `"${p.kind === 'drain' ? p.node.hostname : ''}" stops receiving tasks and Swarm moves its running tasks to other nodes.`,
    },
    demote: {
        title: 'Demote manager',
        label: 'Demote',
        description: (p) =>
            `"${p.kind === 'demote' ? p.node.hostname : ''}" stops taking part in cluster decisions. Keep an odd number of managers for quorum.`,
    },
};

export function SwarmPanel({
    server,
    managers = [],
    onClose,
}: {
    server: { id: number; name: string } | null;
    /** The user's other servers that manage a Swarm, which this one can join. */
    managers?: SwarmManagerServer[];
    onClose: () => void;
}) {
    const load = useHttp<Record<string, never>, SwarmOverview>({});
    const act = useHttp<Record<string, string>, unknown>({});
    const [overview, setOverview] = useState<SwarmOverview | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [loading, setLoading] = useState(false);
    const [busy, setBusy] = useState<string | null>(null);
    const [pending, setPending] = useState<Pending | null>(null);
    const [managing, setManaging] = useState<SwarmNode | null>(null);
    const [joining, setJoining] = useState(false);
    const serverId = server?.id;

    const apply = (response: unknown) => {
        setOverview(response as SwarmOverview);
        setError(null);
    };
    const fail = (response: { data: unknown }) => {
        toast.error(errorMessage(response.data) ?? 'The Swarm command failed.');
    };

    const refresh = useCallback(() => {
        if (serverId === undefined) return;
        setLoading(true);
        load.get(`/servers/${serverId}/swarm`, {
            onSuccess: apply,
            onHttpException: (response) => setError(errorMessage(response.data) ?? 'Could not read the Swarm state.'),
            onFinish: () => setLoading(false),
        }).catch(() => setLoading(false));
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [serverId]);

    useEffect(() => {
        setOverview(null);
        setError(null);
        refresh();
    }, [refresh]);

    const updateNode = (node: SwarmNode, change: NodeChange) => {
        setBusy(node.id);
        act.transform(() => change as unknown as Record<string, string>);
        act.patch(`/servers/${serverId}/swarm/nodes/${node.id}`, {
            onSuccess: () => {
                toast.success(`${node.hostname || 'Node'} updated.`);
                refresh();
            },
            onHttpException: fail,
            onFinish: () => setBusy(null),
        }).catch(() => setBusy(null));
    };

    const confirm = () => {
        const current = pending;
        setPending(null);
        if (!current || serverId === undefined) return;
        act.transform(() => ({}));
        const done = (message: string) => () => {
            toast.success(message);
            refresh();
        };
        const options = (message: string) => ({
            onSuccess: done(message),
            onHttpException: fail,
            onFinish: () => setBusy(null),
        });

        switch (current.kind) {
            case 'init':
                setBusy('swarm');
                act.post(`/servers/${serverId}/swarm`, options('Swarm initialized.')).catch(() => setBusy(null));
                break;
            case 'leave':
                setBusy('swarm');
                // The server refuses to dissolve a Swarm that still runs stacks until it is told to force.
                act.delete(`/servers/${serverId}/swarm`, {
                    onSuccess: done('Left the Swarm.'),
                    onHttpException: (response) => {
                        const code = (response.data as { code?: string } | null)?.code;
                        if (code === 'last_manager') setPending({ kind: 'forceLeave' });
                        else fail(response);
                    },
                    onFinish: () => setBusy(null),
                }).catch(() => setBusy(null));
                break;
            case 'forceLeave':
                setBusy('swarm');
                act.delete(`/servers/${serverId}/swarm?force=1`, options('Left the Swarm.')).catch(() => setBusy(null));
                break;
            case 'remove':
                setBusy(current.node.id);
                act.delete(`/servers/${serverId}/swarm/nodes/${current.node.id}`, options('Node removed.')).catch(() =>
                    setBusy(null),
                );
                break;
            case 'drain':
                updateNode(current.node, { availability: 'drain' });
                break;
            case 'demote':
                updateNode(current.node, { role: 'worker' });
                break;
        }
    };

    const status = overview?.status;
    const working = busy === 'swarm';
    const lastManager = Boolean(status && status.managers <= 1);
    const hostname = pending?.kind === 'remove' ? pending.node.hostname : server?.name;

    return (
        <>
            <Sheet open={server !== null} onOpenChange={(open) => !open && onClose()}>
                <SheetContent side="right" className="w-full sm:data-[side=right]:max-w-[620px]">
                    <SheetHeader>
                        <SheetTitle className="flex items-center gap-2 pr-8">
                            <Network className="size-4 shrink-0 text-muted-foreground" />
                            <span className="truncate">{server ? `${server.name} Swarm` : 'Swarm'}</span>
                        </SheetTitle>
                        <SheetDescription>Cluster state, join tokens and node management.</SheetDescription>
                    </SheetHeader>

                    <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-6 py-5">
                        <Section
                            title="Cluster"
                            action={
                                <div className="flex items-center gap-1.5">
                                    {status && (
                                        <StatusBadge tone={status.active ? 'success' : 'neutral'}>
                                            {status.active ? (status.manager ? 'manager' : 'worker') : status.state}
                                        </StatusBadge>
                                    )}
                                    <Button
                                        type="button"
                                        size="icon-xs"
                                        variant="ghost"
                                        onClick={refresh}
                                        aria-label="Refresh Swarm"
                                    >
                                        <RefreshCw className={loading ? 'size-3 animate-spin' : 'size-3'} />
                                    </Button>
                                </div>
                            }
                        >
                            {error ? (
                                <p className="px-4 py-3 text-xs text-destructive">{error}</p>
                            ) : !status ? (
                                <p className="px-4 py-3 text-xs text-muted-foreground">
                                    {loading ? 'Reading the Swarm…' : 'No data yet.'}
                                </p>
                            ) : (
                                <div className="space-y-3 px-4 py-3">
                                    {status.active ? (
                                        <dl className="grid grid-cols-3 gap-3 text-xs">
                                            <div>
                                                <dt className="text-muted-foreground">Nodes</dt>
                                                <dd className="font-mono text-sm text-foreground tabular-nums">
                                                    {status.nodes || overview?.nodes.length || '—'}
                                                </dd>
                                            </div>
                                            <div>
                                                <dt className="text-muted-foreground">Managers</dt>
                                                <dd className="font-mono text-sm text-foreground tabular-nums">
                                                    {status.managers || '—'}
                                                </dd>
                                            </div>
                                            <div className="min-w-0">
                                                <dt className="text-muted-foreground">Address</dt>
                                                <dd className="truncate font-mono text-sm text-foreground">
                                                    {status.node_addr ?? '—'}
                                                </dd>
                                            </div>
                                        </dl>
                                    ) : (
                                        <p className="text-xs text-muted-foreground">
                                            This server is a standalone Docker host. Initialize a Swarm to manage nodes
                                            and deploy stacks across a cluster.
                                        </p>
                                    )}
                                    {status.error && <p className="text-xs text-destructive">{status.error}</p>}
                                    <div className="flex justify-end">
                                        {status.active ? (
                                            <Button
                                                type="button"
                                                size="sm"
                                                variant="outline"
                                                disabled={working}
                                                onClick={() => setPending({ kind: 'leave' })}
                                            >
                                                {working && <Loader2 className="size-3.5 animate-spin" />}
                                                Leave Swarm
                                            </Button>
                                        ) : (
                                            <div className="flex gap-2">
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    variant="outline"
                                                    disabled={working}
                                                    onClick={() => setJoining(true)}
                                                >
                                                    <LogIn className="size-3.5" />
                                                    Join a Swarm
                                                </Button>
                                                <Button
                                                    type="button"
                                                    size="sm"
                                                    disabled={working}
                                                    onClick={() => setPending({ kind: 'init' })}
                                                >
                                                    {working && <Loader2 className="size-3.5 animate-spin" />}
                                                    Initialize Swarm
                                                </Button>
                                            </div>
                                        )}
                                    </div>
                                </div>
                            )}
                        </Section>

                        {serverId !== undefined && <JoinTokens server={serverId} enabled={Boolean(status?.manager)} />}

                        {status?.manager && overview && (
                            <Nodes
                                nodes={overview.nodes}
                                busy={busy}
                                lastManager={lastManager}
                                onUpdate={updateNode}
                                onAsk={setPending}
                                onManage={setManaging}
                            />
                        )}
                    </div>
                </SheetContent>
            </Sheet>

            <NodeSheet
                node={managing ? (overview?.nodes.find((node) => node.id === managing.id) ?? managing) : null}
                lastManager={lastManager}
                busy={managing !== null && busy === managing.id}
                onClose={() => setManaging(null)}
                onUpdate={updateNode}
                onAsk={(kind, node) => setPending({ kind, node })}
            />
            {server && (
                <JoinSwarmSheet
                    serverId={server.id}
                    serverName={server.name}
                    managers={managers}
                    open={joining}
                    onClose={() => setJoining(false)}
                    onJoined={refresh}
                />
            )}

            <ConfirmDialog
                open={pending !== null}
                onClose={() => setPending(null)}
                onConfirm={confirm}
                title={pending ? COPY[pending.kind].title : ''}
                description={pending ? COPY[pending.kind].description(pending) : ''}
                confirmLabel={pending ? COPY[pending.kind].label : 'Confirm'}
                typeToConfirm={pending && ['forceLeave', 'remove'].includes(pending.kind) ? hostname : undefined}
            />
        </>
    );
}
