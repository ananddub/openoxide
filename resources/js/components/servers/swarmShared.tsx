import { useHttp, usePage } from '@inertiajs/react';
import { Check, Copy, Crown, Loader2, Pencil, Trash2 } from 'lucide-react';
import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState } from 'react';
import { copyText } from '../../lib/clipboard';
import { errorMessage } from '../../lib/errorMessage';
import { cn } from '../../lib/utils';
import { echoEnabled } from '../../lib/reverb';
import { toast } from '../../lib/toast';
import { ACTION_LABEL, SwarmRealtime, type SwarmOperationEvent } from '../../hooks/useSwarmOperations';
import { RowMenu } from '../ListKit';
import { Field } from '../shared/FormKit';
import { Button } from '../ui/button';
import { StatusBadge } from '../ui/table';
import { DropdownMenuItem } from '../ui/dropdown';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import type {
    ClusterSnapshot,
    NodeChange,
    SwarmClusterRef,
    SwarmNode,
    SwarmOverview,
    SwarmServerState,
    SwarmSnapshotEvent,
} from './swarmTypes';

export type { SwarmClusterRef } from './swarmTypes';

export type Pending =
    | { kind: 'leave'; server?: { id: number; name: string } }
    | { kind: 'forceLeave'; server?: { id: number; name: string } }
    | { kind: 'remove'; node: SwarmNode; name?: string }
    | { kind: 'demote'; node: SwarmNode; name?: string }
    | { kind: 'promote'; node: SwarmNode; name?: string };

export const PENDING_COPY: Record<
    Pending['kind'],
    { title: string; label: string; description: (p: Pending) => string }
> = {
    leave: {
        title: 'Remove from Swarm',
        label: 'Remove',
        description: (p) =>
            `${p.kind === 'leave' && p.server ? p.server.name : 'This server'} leaves the cluster and its Swarm apps stop. It stays available as a standalone Docker server.`,
    },
    forceLeave: {
        title: 'Remove and stop Swarm apps',
        label: 'Remove',
        description: () =>
            'This is the last manager and Swarm apps are still running. Removing it dissolves the cluster and stops all of them.',
    },
    remove: {
        title: 'Remove from cluster',
        label: 'Remove',
        description: (p) =>
            `Remove "${p.kind === 'remove' ? p.name || p.node.hostname : ''}" from the cluster? Its apps move to other nodes.`,
    },
    demote: {
        title: 'Demote to Worker',
        label: 'Demote to Worker',
        description: (p) =>
            `Do you want to switch ${p.kind === 'demote' ? p.name || p.node.hostname : 'this node'} to Worker?`,
    },
    promote: {
        title: 'Promote to Manager',
        label: 'Switch to Manager',
        description: (p) =>
            `Do you want to switch ${p.kind === 'promote' ? p.name || p.node.hostname : 'this node'} to Manager?`,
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

/** The registered server's name wins over the raw Docker hostname (often `ip-172-…`). */
export function nodeTitle(node: SwarmNode, server?: { name: string } | null): string {
    return server?.name || node.hostname || node.id.slice(0, 12);
}

export function NodeMenu({
    node,
    server,
    onAsk,
    onManage,
}: {
    node: SwarmNode;
    server?: { id: number; name: string } | null;
    onAsk: (pending: Pending) => void;
    onManage: (node: SwarmNode) => void;
}) {
    return (
        <RowMenu label={nodeTitle(node, server)}>
            <DropdownMenuItem className="gap-2 text-xs" onClick={() => onManage(node)}>
                <Pencil className="size-3.5" /> Edit
            </DropdownMenuItem>
            {!node.current && (
                <DropdownMenuItem
                    variant="destructive"
                    className="gap-2 text-xs"
                    onClick={() => onAsk({ kind: 'remove', node })}
                >
                    <Trash2 className="size-3.5" /> Remove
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

const AVAILABILITY_LABEL = {
    active: 'Active',
    pause: 'Paused (no new apps)',
    drain: 'Drain (move apps elsewhere)',
} as const;

function describeChange(change: NodeChange): string {
    if (change.availability) return `now ${AVAILABILITY_LABEL[change.availability]}.`;
    if (change.role) return change.role === 'manager' ? 'promoted to manager.' : 'demoted to worker.';
    return 'updated.';
}

/** The change that puts back what `change` replaced, for the reversible availability and role edits. */
function undoChange(node: SwarmNode, change: NodeChange): NodeChange | null {
    if (change.availability && node.availability !== change.availability)
        return { availability: node.availability as NodeChange['availability'] };
    if (change.role && node.role !== change.role) return { role: node.role as NodeChange['role'] };
    return null;
}

/** Keeps the newer of two reads of the same cluster. */
function newest(current: ClusterSnapshot | undefined, incoming: ClusterSnapshot): ClusterSnapshot {
    return current?.synced_at && incoming.synced_at && current.synced_at > incoming.synced_at ? current : incoming;
}

function merged(
    current: Record<number, ClusterSnapshot>,
    incoming: ClusterSnapshot[] | undefined,
): Record<number, ClusterSnapshot> {
    if (!incoming?.length) return current;
    const next = { ...current };
    for (const snapshot of incoming) next[snapshot.server_id] = newest(next[snapshot.server_id], snapshot);
    return next;
}

const SYNC_TIMEOUT_MS = 60_000;
const POLL_MS = 4000;
const SAFETY_POLL_MS = 15_000;

export function useSwarmCluster(
    serverId: number | undefined,
    clusters?: SwarmClusterRef[],
    initial?: ClusterSnapshot[],
) {
    const requestSync = useHttp<Record<string, number[]>, { pending: number[] }>({});
    const act = useHttp<Record<string, string>, unknown>({});
    // The stored snapshots paint first; sockets and syncs only ever replace them.
    const [snapshots, setSnapshots] = useState<Record<number, ClusterSnapshot>>(() => merged({}, initial));
    const [liveClusters, setLiveClusters] = useState(clusters);
    const [serverStates, setServerStates] = useState<Record<number, SwarmServerState>>({});
    // Servers being read again, with the `synced_at` they had when the read was asked for.
    const [syncing, setSyncing] = useState<Record<number, string | null>>({});
    const snapshotsRef = useRef(snapshots);
    snapshotsRef.current = snapshots;
    // Operations that are queued or running, from the broadcasts of every session, this one included.
    const [operations, setOperations] = useState<Record<string, SwarmOperationEvent>>({});
    const intents = useRef(new Map<string, Intent>());
    const settled = useRef(new Set<string>());
    const earlySettled = useRef(new Map<string, SwarmOperationEvent>());
    const [pending, setPending] = useState<Pending | null>(null);
    const userId = usePage<{ auth?: { user?: { id: number } | null } }>().props.auth?.user?.id;

    const fail = (response: { data: unknown }) => {
        toast.error(errorMessage(response.data) ?? 'The Swarm command failed.');
    };

    const clusterKey = clusters
        ?.map((cluster) => cluster.server_id)
        .sort((a, b) => a - b)
        .join(',');
    const allMode = clusters !== undefined;
    const ids = useMemo(
        () =>
            allMode
                ? (liveClusters ?? []).map((cluster) => cluster.server_id)
                : serverId === undefined
                  ? []
                  : [serverId],
        [allMode, liveClusters, serverId],
    );
    const idsKey = ids.join(',');

    // A new page visit brings its own clusters and snapshots; they merge into what sockets delivered.
    useEffect(() => {
        setLiveClusters(clusters);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [clusterKey]);
    useEffect(() => {
        setSnapshots((current) => merged(current, initial));
    }, [initial]);

    const apply = useCallback((incoming: ClusterSnapshot[]) => {
        setSnapshots((current) => merged(current, incoming));
        setSyncing((current) => {
            const next = { ...current };
            for (const snapshot of incoming) {
                if (snapshot.server_id in next && snapshot.synced_at !== next[snapshot.server_id])
                    delete next[snapshot.server_id];
            }
            return Object.keys(next).length === Object.keys(current).length ? current : next;
        });
    }, []);

    const handleSnapshot = useEffectEvent((event: SwarmSnapshotEvent) => {
        apply(event.snapshots);
        if (allMode) setLiveClusters(event.clusters);
        setServerStates((current) => {
            const next = { ...current };
            for (const state of event.servers) next[state.id] = state;
            return next;
        });
    });

    const awaiting = ids.some((id) => !snapshots[id]);
    const syncingNow = Object.keys(syncing).length > 0;
    const syncingRef = useRef(syncingNow);
    syncingRef.current = syncingNow;
    const loading = awaiting || syncingNow;

    /** Reads the stored snapshots; it never reaches a host, and a stale one queues the single background sync. */
    const pull = useCallback(async () => {
        const reads = await Promise.all(
            ids.map((id) =>
                fetch(`/servers/${id}/swarm`, { headers: { Accept: 'application/json' }, credentials: 'same-origin' })
                    .then(
                        async (response) => ((await response.json()) as { snapshot: ClusterSnapshot | null }).snapshot,
                    )
                    .catch(() => null),
            ),
        );
        apply(reads.filter((snapshot) => snapshot !== null));
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [idsKey, apply]);

    // The sheet has no stored snapshot to start from, so it reads the cache once. After that the socket
    // delivers; polling the cache is only the safety net for a missed broadcast, or for no socket at all.
    useEffect(() => {
        if (ids.some((id) => !snapshotsRef.current[id]) && !initial?.length) void pull();
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [idsKey]);
    useEffect(() => {
        if (ids.length === 0 || !loading) return;
        const timer = setInterval(() => void pull(), echoEnabled ? SAFETY_POLL_MS : POLL_MS);
        return () => clearInterval(timer);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [idsKey, loading, pull]);

    /** Asks for a fresh read; concurrent asks from any session share one sync and one broadcast. */
    const refresh = useCallback(() => {
        if (ids.length === 0 || syncingRef.current) return;
        syncingRef.current = true;
        setSyncing(Object.fromEntries(ids.map((id) => [id, snapshotsRef.current[id]?.synced_at ?? null])));
        requestSync.transform(() => ({ server_ids: ids }));
        requestSync
            .post('/swarm/syncs', {
                onSuccess: (response: unknown) => {
                    const waiting = new Set((response as { pending: number[] }).pending);
                    setSyncing((current) =>
                        Object.fromEntries(Object.entries(current).filter(([id]) => waiting.has(Number(id)))),
                    );
                },
                onHttpException: () => setSyncing({}),
            })
            .catch(() => setSyncing({}));
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [idsKey]);

    useEffect(() => {
        if (!syncingNow) return;
        const expire = setTimeout(() => setSyncing({}), SYNC_TIMEOUT_MS);
        return () => clearTimeout(expire);
    }, [syncingNow]);

    useEffect(() => {
        setPending(null);
    }, [serverId, allMode]);

    const { overview, error } = useMemo(() => {
        const parts = ids.flatMap((id) => {
            const snapshot = snapshots[id];
            return snapshot?.overview ? [{ serverId: id, overview: snapshot.overview }] : [];
        });
        const failure = ids.map((id) => snapshots[id]?.error).find(Boolean) ?? null;
        if (allMode) {
            if (ids.length === 0) return { overview: mergeOverviews([]), error: null };
            if (parts.length === 0) return { overview: null, error: failure };
            return { overview: mergeOverviews(parts), error: null };
        }
        return { overview: parts[0]?.overview ?? null, error: parts.length === 0 ? failure : null };
    }, [ids, snapshots, allMode]);

    const finish = (event: SwarmOperationEvent, intent: Intent) => {
        if (event.phase === 'completed') {
            if (intent.completed) intent.completed(event);
            else toast.success([event.message ?? 'Swarm command finished.', ...(event.warnings ?? [])].join(' '));
        } else if (intent.failed) intent.failed(event);
        else toast.error(event.message ?? 'The Swarm command failed.');
    };

    const handleEvent = useEffectEvent((event: SwarmOperationEvent) => {
        if (settled.current.has(event.operation_id)) return;
        if (event.phase === 'completed' || event.phase === 'failed') {
            settled.current.add(event.operation_id);
            setOperations((current) => {
                const { [event.operation_id]: _done, ...rest } = current;
                return rest;
            });
            const intent = intents.current.get(event.operation_id);
            intents.current.delete(event.operation_id);
            if (intent) {
                finish(event, intent);
            } else {
                // Only the session that queued the operation shows a toast; keep the event briefly in
                // case the broadcast arrived before the 202 response registered it via `track`.
                earlySettled.current.set(event.operation_id, event);
                setTimeout(() => earlySettled.current.delete(event.operation_id), 30_000);
            }
            // The snapshot broadcasts normally arrive first; this re-reads the stored ones so a dropped or reordered frame cannot leave a card stale.
            void pull();
        } else {
            setOperations((current) => ({ ...current, [event.operation_id]: event }));
        }
    });

    // A missed broadcast must not leave a card loading forever; jobs time out after ten minutes.
    const running = Object.keys(operations).length;
    useEffect(() => {
        if (running === 0) return;
        const timer = setInterval(() => void pull(), echoEnabled ? SAFETY_POLL_MS : POLL_MS);
        const expire = setTimeout(
            () => {
                setOperations({});
                void pull();
            },
            11 * 60 * 1000,
        );
        return () => {
            clearInterval(timer);
            clearTimeout(expire);
        };
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [running === 0]);

    const activity = useMemo(() => {
        const labels: Record<string, string> = {};
        for (const event of Object.values(operations)) {
            const label = ACTION_LABEL[event.action];
            labels[`server:${event.server_id}`] = label;
            if (event.node_id) labels[event.node_id] = label;
            else if (event.action === 'init' || event.action === 'leave') {
                labels[`cluster:${event.server_id}`] = label;
                labels.swarm = label;
            }
        }
        return labels;
    }, [operations]);

    const busy = useMemo(() => {
        const latest = Object.values(operations).at(-1);
        return latest ? (latest.node_id ?? 'swarm') : null;
    }, [operations]);

    /** Sends one cluster command. The server answers `202` at once; progress and outcome arrive as broadcasts. */
    const queue = (
        method: 'post' | 'patch' | 'delete',
        url: string,
        body: Record<string, unknown>,
        intent: Intent = {},
    ) => {
        act.transform(() => body as Record<string, string>);
        act[method](url, {
            onSuccess: (response: unknown) => track(response as SwarmOperationEvent, intent),
            onHttpException: fail,
        }).catch(() => undefined);
    };

    /** Registers an operation the server accepted, so the card shows progress before the first broadcast. */
    const track = (accepted: SwarmOperationEvent, intent: Intent = {}) => {
        const early = earlySettled.current.get(accepted.operation_id);
        if (early) {
            earlySettled.current.delete(accepted.operation_id);
            finish(early, intent);
            return;
        }
        if (settled.current.has(accepted.operation_id)) return;
        intents.current.set(accepted.operation_id, intent);
        setOperations((current) =>
            accepted.operation_id in current ? current : { ...current, [accepted.operation_id]: accepted },
        );
    };

    const updateNode = (node: SwarmNode, change: NodeChange, name = node.hostname || 'Node', undoing = false) => {
        const undo = undoing ? null : undoChange(node, change);
        queue(
            'patch',
            `/servers/${node.server_id ?? serverId}/swarm/nodes/${node.id}`,
            change as Record<string, unknown>,
            {
                completed: (event) => {
                    const warnings = event.warnings ?? [];
                    if (undo) {
                        toast.success([`${name}: ${describeChange(change)}`, ...warnings].join(' '), {
                            action: { label: 'Undo', onClick: () => updateNode(node, undo, name, true) },
                            duration: 8000,
                        });
                    } else toast.success(undoing ? `${name}: change undone.` : `${name} updated.`);
                },
                failed: (event) => toast.error(event.message ?? 'The Swarm command failed.'),
            },
        );
    };

    const initSwarm = (target?: { id: number }) => {
        const id = target?.id ?? serverId;
        if (id === undefined) return;
        queue('post', `/servers/${id}/swarm`, {});
    };

    const confirm = (resolveName?: (node: SwarmNode) => string) => {
        const current = pending;
        setPending(null);
        if (!current) return;
        const nodeServer = 'node' in current ? current.node.server_id : undefined;
        const leaveServer = current.kind === 'leave' || current.kind === 'forceLeave' ? current.server?.id : undefined;
        if (serverId === undefined && nodeServer === undefined && leaveServer === undefined) return;
        const nodeName = (node: SwarmNode, explicit?: string) =>
            explicit || resolveName?.(node) || node.hostname || 'Node';

        switch (current.kind) {
            case 'leave':
                // The job refuses to dissolve a Swarm that still runs stacks until it is told to force.
                queue(
                    'delete',
                    `/servers/${leaveServer ?? serverId}/swarm`,
                    {},
                    {
                        failed: (event) => {
                            if (event.code === 'last_manager')
                                setPending({ kind: 'forceLeave', server: current.server });
                            else toast.error(event.message ?? 'The Swarm command failed.');
                        },
                    },
                );
                break;
            case 'forceLeave':
                queue('delete', `/servers/${leaveServer ?? serverId}/swarm?force=1`, {});
                break;
            case 'demote':
                updateNode(current.node, { role: 'worker' }, nodeName(current.node, current.name));
                break;
            case 'promote':
                updateNode(current.node, { role: 'manager' }, nodeName(current.node, current.name));
                break;
            case 'remove':
                queue('delete', `/servers/${current.node.server_id ?? serverId}/swarm/nodes/${current.node.id}`, {});
                break;
        }
    };

    return {
        overview,
        error,
        loading,
        syncing: syncingNow,
        serverStates,
        clusters: liveClusters,
        busy,
        activity,
        pending,
        setPending,
        refresh,
        updateNode,
        initSwarm,
        confirm,
        queue,
        track,
        /** Render once per page: it listens for the operation broadcasts. */
        realtime:
            echoEnabled && userId !== undefined ? (
                <SwarmRealtime userId={userId} onEvent={handleEvent} onSnapshot={handleSnapshot} />
            ) : null,
        working: busy === 'swarm',
        lastManager: Boolean(overview?.status && overview.status.managers <= 1),
    };
}

/** What the session that queued an operation does with its outcome, instead of the plain toast. */
interface Intent {
    completed?: (event: SwarmOperationEvent) => void;
    failed?: (event: SwarmOperationEvent) => void;
}
