import { router, useHttp } from '@inertiajs/react';
import { Check, Copy, Crown, Loader2, Pencil, Trash2 } from 'lucide-react';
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
    | { kind: 'leave'; server?: { id: number; name: string } }
    | { kind: 'forceLeave'; server?: { id: number; name: string } }
    | { kind: 'remove'; node: SwarmNode }
    | { kind: 'demote'; node: SwarmNode }
    | { kind: 'promote'; node: SwarmNode };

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
            `Remove "${p.kind === 'remove' ? p.node.hostname : ''}" from the cluster? Its apps move to other nodes.`,
    },
    demote: {
        title: 'Demote to Worker',
        label: 'Demote to Worker',
        description: (p) => `Do you want to switch ${p.kind === 'demote' ? p.node.hostname : 'this node'} to Worker?`,
    },
    promote: {
        title: 'Promote to Manager',
        label: 'Switch to Manager',
        description: (p) => `Do you want to switch ${p.kind === 'promote' ? p.node.hostname : 'this node'} to Manager?`,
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
                fetch(`/servers/${id}/swarm`, {
                    headers: { Accept: 'application/json' },
                    credentials: 'same-origin',
                })
                    .then(async (response) => {
                        if (!response.ok) throw new Error(errorMessage(await response.json().catch(() => null)) ?? '');
                        return {
                            serverId: id,
                            overview: (await response.json()) as SwarmOverview,
                        };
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

    const settle = () => {
        refresh();
        router.reload({ only: ['servers', 'clusters'] });
    };

    const updateNode = (node: SwarmNode, change: NodeChange, name = node.hostname || 'Node', undoing = false) => {
        setBusy(node.id);
        act.transform(() => change as unknown as Record<string, string>);
        act.patch(`/servers/${node.server_id ?? serverId}/swarm/nodes/${node.id}`, {
            onSuccess: () => {
                const undo = undoing ? null : undoChange(node, change);
                if (undo) {
                    toast.success(`${name}: ${describeChange(change)}`, {
                        action: {
                            label: 'Undo',
                            onClick: () => updateNode(node, undo, name, true),
                        },
                        duration: 8000,
                    });
                } else toast.success(undoing ? `${name}: change undone.` : `${name} updated.`);
                settle();
            },
            onHttpException: fail,
            onFinish: () => setBusy(null),
        }).catch(() => setBusy(null));
    };

    const initSwarm = () => {
        if (serverId === undefined) return;
        setBusy('swarm');
        act.transform(() => ({}));
        act.post(`/servers/${serverId}/swarm`, {
            onSuccess: () => {
                toast.success('Swarm initialized.');
                settle();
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
        const leaveServer = current.kind === 'leave' || current.kind === 'forceLeave' ? current.server?.id : undefined;
        if (serverId === undefined && nodeServer === undefined && leaveServer === undefined) return;
        act.transform(() => ({}));
        const done = (message: string) => () => {
            toast.success(message);
            settle();
        };
        const options = (message: string) => ({
            onSuccess: done(message),
            onHttpException: fail,
            onFinish: () => setBusy(null),
        });

        switch (current.kind) {
            case 'leave':
                setBusy('swarm');
                // The server refuses to dissolve a Swarm that still runs stacks until it is told to force.
                act.delete(`/servers/${leaveServer ?? serverId}/swarm`, {
                    onSuccess: done('Left the Swarm.'),
                    onHttpException: (response) => {
                        const code = (response.data as { code?: string } | null)?.code;
                        if (code === 'last_manager') setPending({ kind: 'forceLeave', server: current.server });
                        else fail(response);
                    },
                    onFinish: () => setBusy(null),
                }).catch(() => setBusy(null));
                break;
            case 'forceLeave':
                setBusy('swarm');
                act.delete(`/servers/${leaveServer ?? serverId}/swarm?force=1`, options('Left the Swarm.')).catch(() =>
                    setBusy(null),
                );
                break;
            case 'demote':
                updateNode(current.node, { role: 'worker' });
                break;
            case 'promote':
                updateNode(current.node, { role: 'manager' });
                break;
            case 'remove':
                setBusy(current.node.id);
                act.delete(
                    `/servers/${current.node.server_id ?? serverId}/swarm/nodes/${current.node.id}`,
                    options('Node removed.'),
                ).catch(() => setBusy(null));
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
        initSwarm,
        confirm,
        working: busy === 'swarm',
        lastManager: Boolean(overview?.status && overview.status.managers <= 1),
    };
}
