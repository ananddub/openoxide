import { useHttp } from '@inertiajs/react';
import { KeyRound, Loader2, LogIn, Network, RefreshCw } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { errorMessage } from '../../lib/errorMessage';
import { toast } from '../../lib/toast';
import { ConfirmDialog } from '../ListKit';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { JoinSwarmSheet } from './JoinSwarmSheet';
import { NodeSheet } from './NodeSheet';
import {
    CopyLine,
    DotLabel,
    NodeAvailability,
    NodeMenu,
    NodeRole,
    NodeStatus,
    PENDING_COPY,
    type Pending,
    labelText,
    nodeTitle,
    useSwarmCluster,
} from './swarmShared';
import type { SwarmManagerServer, SwarmNode } from './swarmTypes';

export type { SwarmNode, SwarmOverview, SwarmStatus } from './swarmTypes';

interface JoinCommands {
    worker_token: string;
    manager_token: string;
    worker_command: string;
    manager_command: string;
}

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
    server,
    busy,
    onAsk,
    onManage,
}: {
    nodes: SwarmNode[];
    server?: { id: number; name: string } | null;
    busy: string | null;
    onAsk: (pending: Pending) => void;
    onManage: (node: SwarmNode) => void;
}) {
    return (
        <Section title={`Nodes (${nodes.length})`}>
            {nodes.length === 0 ? (
                <p className="px-4 py-3 text-xs text-muted-foreground">No nodes reported.</p>
            ) : (
                <ul className="divide-y divide-border">
                    {nodes.map((node) => {
                        const nodeServer = node.current ? server : null;
                        return (
                            <li key={node.id} className="flex items-start justify-between gap-3 px-4 py-3">
                                <div className="min-w-0 space-y-2">
                                    <div className="flex flex-wrap items-center gap-x-2 gap-y-1.5">
                                        <span className="truncate text-sm font-medium text-foreground">
                                            {nodeTitle(node, nodeServer)}
                                        </span>
                                        {node.current && (
                                            <span className="text-xs text-muted-foreground">this server</span>
                                        )}
                                    </div>
                                    <div className="flex flex-wrap items-center gap-1.5">
                                        <NodeRole node={node} />
                                        <NodeAvailability node={node} />
                                        <NodeStatus node={node} />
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
                                            {labelText(node)}
                                        </p>
                                    )}
                                </div>
                                {busy === node.id ? (
                                    <Loader2 className="mt-1 size-4 shrink-0 animate-spin text-muted-foreground" />
                                ) : (
                                    <NodeMenu node={node} server={nodeServer} onAsk={onAsk} onManage={onManage} />
                                )}
                            </li>
                        );
                    })}
                </ul>
            )}
        </Section>
    );
}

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
    const serverId = server?.id;
    const cluster = useSwarmCluster(serverId);
    const { overview, error, loading, busy, pending, setPending, refresh, updateNode, working, lastManager } = cluster;
    const [managing, setManaging] = useState<SwarmNode | null>(null);
    const [joining, setJoining] = useState(false);

    const status = overview?.status;

    return (
        <>
            {cluster.realtime}
            <Sheet open={server !== null} onOpenChange={(open) => !open && onClose()}>
                <SheetContent side="right">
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
                                <div className="flex items-center gap-2.5">
                                    {status && (
                                        <DotLabel
                                            tone={status.active ? 'success' : 'muted'}
                                            className="text-xs text-muted-foreground"
                                        >
                                            {status.active ? (status.manager ? 'manager' : 'worker') : status.state}
                                        </DotLabel>
                                    )}
                                    <Button
                                        type="button"
                                        size="icon-xs"
                                        variant="ghost"
                                        onClick={refresh}
                                        disabled={cluster.syncing}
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
                                                    onClick={() => cluster.initSwarm()}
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
                                server={server}
                                busy={busy}
                                onAsk={setPending}
                                onManage={setManaging}
                            />
                        )}
                    </div>
                </SheetContent>
            </Sheet>

            <NodeSheet
                node={managing ? (overview?.nodes.find((node) => node.id === managing.id) ?? managing) : null}
                server={managing?.current ? server : null}
                lastManager={lastManager}
                hasWorkers={Boolean(overview?.nodes.some((node) => node.role === 'worker'))}
                busy={managing !== null && busy === managing.id}
                onClose={() => setManaging(null)}
                onUpdate={(node, change) => updateNode(node, change, nodeTitle(node, node.current ? server : null))}
            />
            {server && (
                <JoinSwarmSheet
                    serverId={server.id}
                    serverName={server.name}
                    managers={managers}
                    open={joining}
                    onClose={() => setJoining(false)}
                    onQueued={cluster.track}
                />
            )}

            <ConfirmDialog
                open={pending !== null}
                onClose={() => setPending(null)}
                onConfirm={() => cluster.confirm((node) => nodeTitle(node, node.current ? server : null))}
                title={pending ? PENDING_COPY[pending.kind].title : ''}
                description={pending ? PENDING_COPY[pending.kind].description(pending) : ''}
                confirmLabel={pending ? PENDING_COPY[pending.kind].label : 'Confirm'}
            />
        </>
    );
}
