import { useHttp } from '@inertiajs/react';
import { Check, Copy, Crown, Loader2, Network, Pause, Play, SlidersHorizontal, Trash2, UserCog } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { copyText } from '../../lib/clipboard';
import { errorMessage } from '../../lib/errorMessage';
import { cn } from '../../lib/utils';
import { toast } from '../../lib/toast';
import { RowMenu } from '../ListKit';
import { Field } from '../shared/FormKit';
import { Button } from '../ui/button';
import { StatusBadge } from '../ui/table';
import { DropdownMenuItem } from '../ui/dropdown';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import type { NodeChange, SwarmNode, SwarmOverview } from './swarmTypes';

export type Pending =
    | { kind: 'init' }
    | { kind: 'leave' }
    | { kind: 'forceLeave' }
    | { kind: 'remove'; node: SwarmNode }
    | { kind: 'drain'; node: SwarmNode }
    | { kind: 'demote'; node: SwarmNode };

export const PENDING_COPY: Record<
    Pending['kind'],
    { title: string; label: string; description: (p: Pending) => string }
> = {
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

export type DotTone = 'success' | 'danger' | 'warning' | 'info' | 'muted';

const DOT_CLASS: Record<DotTone, string> = {
    success: 'bg-emerald-500',
    danger: 'bg-rose-500',
    warning: 'bg-amber-500',
    info: 'bg-sky-500',
    muted: 'bg-muted-foreground/50',
};

/** A small status dot followed by plain text. */
export function DotLabel({
    tone,
    children,
    className,
}: {
    tone: DotTone;
    children: React.ReactNode;
    className?: string;
}) {
    return (
        <span className={cn('inline-flex min-w-0 items-center gap-1.5', className)}>
            <span aria-hidden className={cn('size-1.5 shrink-0 rounded-full', DOT_CLASS[tone])} />
            <span className="truncate">{children}</span>
        </span>
    );
}

export const AVAILABILITY_TONE: Record<string, DotTone> = {
    active: 'success',
    pause: 'warning',
    drain: 'info',
};

const BADGE_TONE = {
    success: 'success',
    danger: 'danger',
    warning: 'warning',
    info: 'info',
    muted: 'neutral',
} as const;

function ToneBadge({ tone, children }: { tone: DotTone; children: React.ReactNode }) {
    return (
        <StatusBadge tone={BADGE_TONE[tone]}>
            <span className="capitalize">{children}</span>
        </StatusBadge>
    );
}

export function NodeRole({ node }: { node: SwarmNode }) {
    return (
        <ToneBadge tone={node.role === 'manager' ? 'info' : 'muted'}>
            {node.leader && <Crown className="mr-1 inline size-3 align-[-1px]" />}
            {node.leader ? 'leader' : node.role}
        </ToneBadge>
    );
}

export function NodeAvailability({ node }: { node: SwarmNode }) {
    return <ToneBadge tone={AVAILABILITY_TONE[node.availability] ?? 'muted'}>{node.availability}</ToneBadge>;
}

export function nodeStatusTone(node: SwarmNode): DotTone {
    return node.status === 'ready' ? 'success' : 'danger';
}

export function NodeStatus({ node }: { node: SwarmNode }) {
    return <ToneBadge tone={nodeStatusTone(node)}>{node.status || 'unknown'}</ToneBadge>;
}

export function NodeMenu({
    node,
    lastManager,
    onUpdate,
    onAsk,
    onManage,
}: {
    node: SwarmNode;
    lastManager: boolean;
    onUpdate: (node: SwarmNode, change: NodeChange) => void;
    onAsk: (pending: Pending) => void;
    onManage: (node: SwarmNode) => void;
}) {
    return (
        <RowMenu label={node.hostname || node.id}>
            <DropdownMenuItem className="gap-2 text-xs" onClick={() => onManage(node)}>
                <SlidersHorizontal className="size-3.5" /> Manage node
            </DropdownMenuItem>
            {node.availability !== 'active' && (
                <DropdownMenuItem className="gap-2 text-xs" onClick={() => onUpdate(node, { availability: 'active' })}>
                    <Play className="size-3.5" /> Activate
                </DropdownMenuItem>
            )}
            {node.availability !== 'pause' && (
                <DropdownMenuItem className="gap-2 text-xs" onClick={() => onUpdate(node, { availability: 'pause' })}>
                    <Pause className="size-3.5" /> Pause
                </DropdownMenuItem>
            )}
            {node.availability !== 'drain' && (
                <DropdownMenuItem className="gap-2 text-xs" onClick={() => onAsk({ kind: 'drain', node })}>
                    <Network className="size-3.5" /> Drain
                </DropdownMenuItem>
            )}
            {node.role === 'worker' ? (
                <DropdownMenuItem className="gap-2 text-xs" onClick={() => onUpdate(node, { role: 'manager' })}>
                    <UserCog className="size-3.5" /> Promote to manager
                </DropdownMenuItem>
            ) : (
                <DropdownMenuItem
                    className="gap-2 text-xs"
                    disabled={lastManager}
                    onClick={() => onAsk({ kind: 'demote', node })}
                >
                    <UserCog className="size-3.5" /> {lastManager ? 'Last manager' : 'Demote to worker'}
                </DropdownMenuItem>
            )}
            {!node.current && (
                <DropdownMenuItem
                    variant="destructive"
                    className="gap-2 text-xs"
                    onClick={() => onAsk({ kind: 'remove', node })}
                >
                    <Trash2 className="size-3.5" /> Remove node
                </DropdownMenuItem>
            )}
        </RowMenu>
    );
}

const TOKEN_STYLES = {
    command: 'font-medium text-violet-600 dark:text-[#c4a5ff]',
    flag: 'text-blue-600 dark:text-[#7cb4ff]',
    secret: 'text-teal-700 dark:text-[#7fd6b4]',
    address: 'text-orange-700 dark:text-[#f0a070]',
    plain: '',
} as const;

function tokenKind(word: string, index: number): keyof typeof TOKEN_STYLES {
    if (word.startsWith('-')) return 'flag';
    if (/^(\[[0-9a-f:]+\]|[\w.-]+):\d{1,5}$/i.test(word)) return 'address';
    if (word.startsWith('SWMTKN-')) return 'secret';
    return index < 3 ? 'command' : 'plain';
}

/** Colours a shell command's words; whitespace is kept so the text reads exactly as the copied string. */
function HighlightedCommand({ value }: { value: string }) {
    let word = 0;
    return (
        <>
            {value.split(/(\s+)/).map((part, i) => {
                if (part === '' || /^\s+$/.test(part)) return part;
                return (
                    <span key={i} className={TOKEN_STYLES[tokenKind(part, word++)]}>
                        {part}
                    </span>
                );
            })}
        </>
    );
}

export function CopyLine({ label, hint, value }: { label: string; hint?: string; value: string }) {
    const [copied, setCopied] = useState(false);

    const copy = async () => {
        if (!(await copyText(value))) return;
        setCopied(true);
        setTimeout(() => setCopied(false), 1500);
    };

    return (
        <Field label={label} hint={hint}>
            <div className="rounded-md border border-input bg-card">
                <code className="block px-3 py-2.5 font-mono text-[11.5px] leading-relaxed break-all text-foreground">
                    <HighlightedCommand value={value} />
                </code>
                <div className="flex justify-end border-t border-border/70 bg-muted/20 px-1.5 py-1">
                    <Button type="button" size="xs" variant="ghost" onClick={copy} aria-label={`Copy ${label}`}>
                        {copied ? <Check className="size-3" /> : <Copy className="size-3" />}
                        {copied ? 'Copied' : 'Copy'}
                    </Button>
                </div>
            </div>
        </Field>
    );
}

/** Join commands for a manager, fetched when the sheet opens. */
export function JoinTokensSheet({ serverId, open, onClose }: { serverId: number; open: boolean; onClose: () => void }) {
    const http = useHttp<Record<string, never>, { worker_command: string; manager_command: string }>({});
    const [commands, setCommands] = useState<{
        worker_command: string;
        manager_command: string;
    } | null>(null);

    useEffect(() => {
        setCommands(null);
        if (!open) return;
        http.get(`/servers/${serverId}/swarm/join-tokens`, {
            onSuccess: (response: unknown) => setCommands(response as NonNullable<typeof commands>),
            onHttpException: (response) => {
                toast.error(errorMessage(response.data) ?? 'Could not read the tokens.');
                onClose();
            },
        }).catch(() => undefined);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, serverId]);

    return (
        <Sheet open={open} onOpenChange={(next) => !next && onClose()}>
            <SheetContent side="right">
                <SheetHeader>
                    <SheetTitle className="pr-8">Join tokens</SheetTitle>
                    <SheetDescription>
                        Run a command on the new server to add it to this Swarm. Tokens grant cluster membership, so
                        keep them private.
                    </SheetDescription>
                </SheetHeader>
                <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                    {commands ? (
                        <>
                            <CopyLine
                                label="Add a worker"
                                hint="Worker nodes run tasks."
                                value={commands.worker_command}
                            />
                            <CopyLine
                                label="Add a manager"
                                hint="Manager nodes also take part in cluster decisions."
                                value={commands.manager_command}
                            />
                        </>
                    ) : (
                        <p className="flex items-center gap-2 text-xs text-muted-foreground">
                            <Loader2 className="size-3.5 animate-spin" /> Reading the tokens…
                        </p>
                    )}
                </div>
            </SheetContent>
        </Sheet>
    );
}

export function labelText(node: SwarmNode): string {
    return Object.entries(node.labels)
        .map(([key, value]) => `${key}=${value}`)
        .join('  ');
}

/** Cluster state and node commands for one server, shared by the Servers sheet and the /swarm page. */
/** One cluster's manager server, as the page lists them under "All". */
export interface SwarmClusterRef {
    cluster_id: string | null;
    server_id: number;
}

function mergeOverviews(parts: { serverId: number; overview: SwarmOverview }[]): SwarmOverview {
    const active = parts.filter((part) => part.overview.status.active);
    const nodes = active.flatMap(({ serverId, overview }) =>
        overview.nodes.map((node) => ({ ...node, server_id: serverId })),
    );
    const first = parts[0]?.overview.status;
    return {
        status: {
            state: active.length > 0 ? 'active' : (first?.state ?? 'inactive'),
            active: active.length > 0,
            manager: false,
            node_id: null,
            node_addr: null,
            nodes: active.reduce((sum, part) => sum + (part.overview.status.nodes || part.overview.nodes.length), 0),
            managers: active.reduce((sum, part) => sum + part.overview.status.managers, 0),
            cluster_id: null,
            error: null,
        },
        nodes,
        nodes_error: parts.find((part) => part.overview.nodes_error)?.overview.nodes_error ?? null,
        clusters: active.length,
    };
}

export function useSwarmCluster(serverId: number | undefined, clusters?: SwarmClusterRef[]) {
    const load = useHttp<Record<string, never>, SwarmOverview>({});
    const act = useHttp<Record<string, string>, unknown>({});
    const [overview, setOverview] = useState<SwarmOverview | null>(null);
    const [error, setError] = useState<string | null>(null);
    const [loading, setLoading] = useState(false);
    const [busy, setBusy] = useState<string | null>(null);
    const [pending, setPending] = useState<Pending | null>(null);

    const fail = (response: { data: unknown }) => {
        toast.error(errorMessage(response.data) ?? 'The Swarm command failed.');
    };

    const clusterKey = clusters?.map((cluster) => cluster.server_id).join(',');

    const refreshAll = useCallback(() => {
        const ids = clusterKey ? clusterKey.split(',').map(Number) : [];
        setLoading(true);
        void Promise.all(
            ids.map((id) =>
                fetch(`/servers/${id}/swarm`, { headers: { Accept: 'application/json' }, credentials: 'same-origin' })
                    .then(async (response) => {
                        if (!response.ok) throw new Error(errorMessage(await response.json().catch(() => null)) ?? '');
                        return { serverId: id, overview: (await response.json()) as SwarmOverview };
                    })
                    .catch(() => null),
            ),
        )
            .then((parts) => {
                const ok = parts.filter((part) => part !== null);
                if (ids.length > 0 && ok.length === 0) setError('Could not read the Swarm state.');
                else {
                    setOverview(mergeOverviews(ok));
                    setError(null);
                }
            })
            .finally(() => setLoading(false));
    }, [clusterKey]);

    const refresh = useCallback(() => {
        if (clusters) return refreshAll();
        if (serverId === undefined) return;
        setLoading(true);
        load.get(`/servers/${serverId}/swarm`, {
            onSuccess: (response: unknown) => {
                setOverview(response as SwarmOverview);
                setError(null);
            },
            onHttpException: (response) => setError(errorMessage(response.data) ?? 'Could not read the Swarm state.'),
            onFinish: () => setLoading(false),
        }).catch(() => setLoading(false));
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [serverId, clusters !== undefined, refreshAll]);

    useEffect(() => {
        setOverview(null);
        setError(null);
        setPending(null);
        refresh();
    }, [refresh]);

    const updateNode = (node: SwarmNode, change: NodeChange) => {
        setBusy(node.id);
        act.transform(() => change as unknown as Record<string, string>);
        act.patch(`/servers/${node.server_id ?? serverId}/swarm/nodes/${node.id}`, {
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
        if (!current) return;
        const nodeServer = 'node' in current ? current.node.server_id : undefined;
        if (serverId === undefined && nodeServer === undefined) return;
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
                act.delete(
                    `/servers/${current.node.server_id ?? serverId}/swarm/nodes/${current.node.id}`,
                    options('Node removed.'),
                ).catch(() => setBusy(null));
                break;
            case 'drain':
                updateNode(current.node, { availability: 'drain' });
                break;
            case 'demote':
                updateNode(current.node, { role: 'worker' });
                break;
        }
    };

    return {
        overview,
        error,
        loading,
        busy,
        pending,
        setPending,
        refresh,
        updateNode,
        confirm,
        working: busy === 'swarm',
        lastManager: Boolean(overview?.status && overview.status.managers <= 1),
    };
}
