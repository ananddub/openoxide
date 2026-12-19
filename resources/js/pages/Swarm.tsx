import { Head, router } from '@inertiajs/react';
import {
    Box,
    Globe,
    KeyRound,
    Layers,
    Loader2,
    Plus,
    LogIn,
    LogOut,
    RefreshCw,
    ShieldCheck,
    Users,
} from 'lucide-react';
import { useCallback, useMemo, useState } from 'react';
import {
    ClearFilters,
    ConfirmDialog,
    FilterMenu,
    ListRegion,
    RowMenu,
    SectionHeader,
    Toolbar,
    ToolbarButton,
    ToolbarSearch,
    ViewGrid,
    ViewToggle,
    type ArchitectureViewMode,
    CARD_SURFACE,
    CardBody,
    CardFooter,
    CardHeader,
    useViewMode,
} from '../components/ListKit';
import { OsLogo, ServerOptionIcon } from '../components/OsLogo';
import { JoinSwarmSheet } from '../components/servers/JoinSwarmSheet';
import { SwarmArchitecture } from '../components/servers/SwarmArchitecture';
import { NodeSheet } from '../components/servers/NodeSheet';
import {
    JoinTokensSheet,
    AVAILABILITY_TONE,
    DotLabel,
    NodeAvailability,
    NodeMenu,
    NodeRole,
    NodeStatus,
    PENDING_COPY,
    nodeTitle,
    labelText,
    useSwarmCluster,
    type SwarmClusterRef,
} from '../components/servers/swarmShared';
import { DropdownMenuItem } from '../components/ui/dropdown';
import type {
    ClusterSnapshot,
    JoinRequest,
    MoveRequest,
    NodeChange,
    SwarmManagerServer,
    SwarmNode,
} from '../components/servers/swarmTypes';
import { allOption, dotOption, iconOption } from '../components/shared/OptionIcons';
import { Button } from '../components/ui/button';
import { SearchSelect } from '../components/ui/search-select';
import { CellTitle, DataTable, PaginationFooter, TableEmpty, Td, Th, Tr, usePagination } from '../components/ui/table';

interface ServerItem {
    id: number;
    name: string;
    host: string;
    public_ip?: string | null;
    os_info?: string | null;
    swarm_role?: 'manager' | 'worker' | null;
    swarm_state?: string | null;
    swarm_node_id?: string | null;
    swarm_cluster_id?: string | null;
}

const ACTION =
    'flex h-9 cursor-pointer items-center gap-1.5 rounded-md px-3 text-xs font-medium transition-colors disabled:pointer-events-none disabled:opacity-50';
const PRIMARY_ACTION = `${ACTION} bg-primary text-primary-foreground hover:opacity-90`;
const OUTLINE_ACTION = `${ACTION} border border-border bg-card text-foreground hover:bg-muted`;

const capitalize = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

const ROLE_OPTIONS = [
    allOption('all', 'Any role', Users),
    iconOption('manager', 'Manager', ShieldCheck),
    iconOption('worker', 'Worker', Box),
];

const AVAILABILITY_OPTIONS = [
    allOption('all', 'Any availability', Layers),
    dotOption('active', 'Active', 'success'),
    dotOption('pause', 'Pause', 'warning'),
    dotOption('drain', 'Drain', 'danger'),
];

function serverDetail(server: ServerItem): string {
    if (!server.swarm_role) return `${server.host} · standalone`;
    const cluster = server.swarm_cluster_id ? ` · ${server.swarm_cluster_id.slice(0, 8)}` : '';
    return `${server.host} · ${server.swarm_role}${cluster}`;
}

/** Match a Swarm node to a registered server by id, host, public IP or hostname (os_info holds only the distro, so the registered name stands in for the hostname). */
export function findNodeServer(servers: ServerItem[], node: SwarmNode, selectedServerId: number | null) {
    const addr = node.addr.split(':')[0];
    const hostname = node.hostname.toLowerCase();
    const clusterId = servers.find((item) => item.id === (node.server_id ?? selectedServerId))?.swarm_cluster_id;
    // A node only claims a server that still belongs to its own cluster; one that moved on is a ghost, even while still `ready`.
    // An unknown cluster still rejects `down` entries.
    const claimable = (item: ServerItem) =>
        clusterId ? !item.swarm_cluster_id || item.swarm_cluster_id === clusterId : node.status !== 'down';
    const candidates = servers.filter(claimable);
    return (
        (node.current ? servers.find((item) => item.id === (node.server_id ?? selectedServerId)) : undefined) ??
        candidates.find((item) => item.swarm_node_id === node.id) ??
        candidates.find((item) => item.host === addr) ??
        candidates.find((item) => item.public_ip === addr) ??
        candidates.find((item) => item.name.toLowerCase() === hostname)
    );
}

export default function Swarm({
    servers: serverProps,
    selectedServerId,
    allServers = false,
    clusters: clusterProps = [],
    initialSnapshots = [],
}: {
    servers: ServerItem[];
    selectedServerId: number | null;
    allServers?: boolean;
    clusters?: SwarmClusterRef[];
    initialSnapshots?: ClusterSnapshot[];
}) {
    const selected = allServers ? null : (serverProps.find((item) => item.id === selectedServerId) ?? null);
    const cluster = useSwarmCluster(selected?.id, allServers ? clusterProps : undefined, initialSnapshots);
    const { overview, error, loading, busy, activity, pending, setPending, refresh, working, lastManager } = cluster;
    const clusters = cluster.clusters ?? clusterProps;
    // Swarm roles follow the pushed snapshots, so a join or leave restyles the cards without a page reload.
    const servers = useMemo(
        () =>
            serverProps.map((item) => {
                const state = cluster.serverStates[item.id];
                return state
                    ? {
                          ...item,
                          swarm_role: state.swarm_role,
                          swarm_state: state.swarm_state,
                          swarm_node_id: state.swarm_node_id ?? item.swarm_node_id,
                          swarm_cluster_id: state.swarm_cluster_id,
                      }
                    : item;
            }),
        [serverProps, cluster.serverStates],
    );
    const server = selected ? (servers.find((item) => item.id === selected.id) ?? null) : null;
    const [view, setView] = useViewMode<ArchitectureViewMode>('swarm-nodes', 'grid', ['grid', 'list', 'architecture']);
    const [search, setSearch] = useState('');
    const [role, setRole] = useState('all');
    const [availability, setAvailability] = useState('all');
    const [managing, setManaging] = useState<SwarmNode | null>(null);
    const [adding, setAdding] = useState(false);
    const [tokens, setTokens] = useState(false);
    const [joinRequest, setJoinRequest] = useState<JoinRequest | null>(null);
    const [moving, setMoving] = useState<MoveRequest | null>(null);

    const status = overview?.status;
    const nodes = useMemo(() => overview?.nodes ?? [], [overview]);
    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return nodes.filter(
            (node) =>
                (role === 'all' || node.role === role) &&
                (availability === 'all' || node.availability === availability) &&
                (!q || `${node.hostname} ${node.addr} ${node.id} ${labelText(node)}`.toLowerCase().includes(q)),
        );
    }, [nodes, search, role, availability]);
    // "All servers" also lists every server that sits idle outside a cluster, so it can be joined to one.
    const standalone = useMemo(() => {
        if (!allServers || role !== 'all' || availability !== 'all') return [];
        const q = search.trim().toLowerCase();
        // A machine that already shows up as a cluster node must not be listed a second time.
        const inCluster = new Set<number>();
        for (const node of nodes) {
            const match = findNodeServer(servers, node, selectedServerId);
            if (match) inCluster.add(match.id);
        }
        return servers.filter(
            (item) =>
                !inCluster.has(item.id) &&
                !item.swarm_role &&
                (!q || `${item.name} ${item.host} standalone`.toLowerCase().includes(q)),
        );
    }, [allServers, servers, nodes, selectedServerId, search, role, availability]);
    const pagination = usePagination(filtered, 'swarm-nodes');
    const filtering = role !== 'all' || availability !== 'all' || search !== '';

    const managers: SwarmManagerServer[] = servers
        .filter((item) => item.swarm_role === 'manager' && item.id !== (joinRequest?.server.id ?? server?.id))
        .map(({ id, name, host, os_info }) => ({ id, name, host, os_info }));
    const serverOptions = [
        allOption('all', 'All servers', Globe),
        ...servers.map((item) => ({
            value: String(item.id),
            label: item.name,
            detail: serverDetail(item),
            icon: <ServerOptionIcon server={item} />,
        })),
    ];

    const nodeServer = useCallback(
        (node: SwarmNode) => findNodeServer(servers, node, selectedServerId),
        [servers, selectedServerId],
    );
    const updateNode = (node: SwarmNode, change: NodeChange) =>
        cluster.updateNode(node, change, nodeTitle(node, nodeServer(node)));

    const confirmMove = () => {
        const request = moving;
        if (!request) return;
        setMoving(null);
        cluster.queue('post', `/servers/${request.server.id}/swarm/joins`, {
            manager_server_id: request.managerId,
            role: request.role,
        });
    };

    const standaloneMenu = (item: ServerItem) => (
        <RowMenu label={item.name}>
            <DropdownMenuItem className="gap-2 text-xs" onClick={() => cluster.initSwarm(item)}>
                <Layers className="size-3.5" /> Init Swarm
            </DropdownMenuItem>
            <DropdownMenuItem className="gap-2 text-xs" onClick={() => setJoinRequest({ server: item })}>
                <LogIn className="size-3.5" /> Add to cluster
            </DropdownMenuItem>
        </RowMenu>
    );

    const select = (id: string) =>
        router.get('/swarm', { server: id }, { preserveState: true, preserveScroll: true, replace: true });

    const hostname = pending && 'node' in pending ? nodeTitle(pending.node, nodeServer(pending.node)) : server?.name;
    const summary = allServers
        ? status?.active
            ? `${overview?.clusters ?? clusters.length} ${overview?.clusters === 1 ? 'cluster' : 'clusters'} · ${status.nodes || nodes.length} nodes · ${status.managers} managers`
            : 'Cluster nodes, join tokens and availability across your servers.'
        : status?.active
          ? `${status.nodes || nodes.length} nodes · ${status.managers} managers${status.node_addr ? ` · ${status.node_addr}` : ''}`
          : 'Cluster nodes, join tokens and availability across your servers.';

    const initBusy = working;
    const hasCluster = servers.some((item) => item.swarm_role === 'manager');
    // Idle servers, or a manager alone in its own cluster: a join replaces that empty Swarm.
    const aloneInCluster = (item: ServerItem) =>
        item.id === server?.id
            ? (status?.nodes ?? 0) <= 1
            : nodes.filter((node) => node.server_id === item.id).length === 1;
    const addable: SwarmManagerServer[] = servers
        .filter((item) => !item.swarm_role || (item.swarm_role === 'manager' && aloneInCluster(item)))
        .sort((a, b) => Number(a.id !== server?.id) - Number(b.id !== server?.id))
        .map(({ id, name, host, os_info }) => ({ id, name, host, os_info }));
    const actions = (
        <>
            {server && status?.manager && (
                <RowMenu label="More Swarm actions">
                    <DropdownMenuItem className="gap-2 text-xs" onClick={() => setTokens(true)}>
                        <KeyRound className="size-3.5" /> Join tokens
                    </DropdownMenuItem>
                </RowMenu>
            )}
            {hasCluster && addable.length > 0 && (
                <button type="button" className={PRIMARY_ACTION} onClick={() => setAdding(true)}>
                    <Plus className="size-3.5" />
                    Add server
                </button>
            )}
            {server && status && !status.active && (
                <button
                    type="button"
                    className={hasCluster ? OUTLINE_ACTION : PRIMARY_ACTION}
                    disabled={initBusy}
                    onClick={() => cluster.initSwarm(server)}
                >
                    {initBusy ? <Loader2 className="size-3.5 animate-spin" /> : <Layers className="size-3.5" />}
                    Init Swarm
                </button>
            )}
            {server && status?.active && (
                <button
                    type="button"
                    className={OUTLINE_ACTION}
                    disabled={working}
                    onClick={() => setPending({ kind: 'leave' })}
                >
                    {working ? <Loader2 className="size-3.5 animate-spin" /> : <LogOut className="size-3.5" />}
                    Remove from Swarm
                </button>
            )}
        </>
    );

    return (
        <>
            <Head title="Swarm" />
            {cluster.realtime}
            <SectionHeader title="Swarm" description={summary} action={actions} />

            {servers.length === 0 ? (
                <TableEmpty
                    icon={<Layers className="size-8" />}
                    title="No servers yet"
                    hint="Add a remote server first, then initialize or join a Swarm from here."
                />
            ) : (
                <>
                    <Toolbar
                        action={
                            <>
                                <ToolbarButton
                                    icon={RefreshCw}
                                    label="Refresh"
                                    onClick={refresh}
                                    disabled={cluster.syncing}
                                />
                                <ViewToggle view={view} onChange={setView} architecture />
                            </>
                        }
                    >
                        {servers.length > 1 && (
                            <SearchSelect
                                variant="toolbar"
                                aria-label="Server"
                                searchPlaceholder="Search servers…"
                                value={allServers ? 'all' : server ? String(server.id) : ''}
                                options={serverOptions}
                                onValueChange={select}
                            />
                        )}
                        <ToolbarSearch value={search} onChange={setSearch} placeholder="Search nodes..." />
                        <FilterMenu title="Role" value={role} options={ROLE_OPTIONS} onChange={setRole} />
                        <FilterMenu
                            title="Availability"
                            value={availability}
                            options={AVAILABILITY_OPTIONS}
                            onChange={setAvailability}
                        />
                        {filtering && (
                            <ClearFilters
                                onClick={() => {
                                    setSearch('');
                                    setRole('all');
                                    setAvailability('all');
                                }}
                            />
                        )}
                    </Toolbar>

                    <ListRegion>
                        {error ? (
                            <TableEmpty title="Could not read the Swarm" hint={error} />
                        ) : !status ? (
                            <TableEmpty title={loading ? 'Reading the Swarm…' : 'No data yet'} />
                        ) : !status.active && standalone.length === 0 ? (
                            <TableEmpty
                                icon={<Layers className="size-8" />}
                                title={
                                    allServers ? 'No Swarm clusters yet' : `${server?.name} is a standalone Docker host`
                                }
                                hint="Initialize a Swarm or join an existing cluster to manage nodes and deploy stacks across servers."
                            />
                        ) : status.active && nodes.length === 0 && standalone.length === 0 ? (
                            <div className="flex flex-col items-center gap-3">
                                <TableEmpty
                                    title="Could not list the cluster's nodes"
                                    hint={overview?.nodes_error ?? 'The Swarm reported no nodes.'}
                                />
                                <Button type="button" variant="outline" size="sm" disabled={loading} onClick={refresh}>
                                    <RefreshCw className={loading ? 'size-3.5 animate-spin' : 'size-3.5'} />
                                    Retry
                                </Button>
                            </div>
                        ) : filtered.length === 0 && standalone.length === 0 ? (
                            <TableEmpty title="No nodes match your filters" />
                        ) : view === 'architecture' && overview ? (
                            <SwarmArchitecture
                                overview={overview}
                                nodes={filtered}
                                standalone={standalone}
                                nodeServer={nodeServer}
                                busy={busy}
                                activity={activity}
                                lastManager={lastManager}
                                onSelectNode={setManaging}
                                onUpdate={updateNode}
                                onAsk={(kind, node) => setPending({ kind, node })}
                                onJoin={setJoinRequest}
                                onMove={setMoving}
                                onInit={cluster.initSwarm}
                            />
                        ) : view === 'grid' ? (
                            <ViewGrid>
                                {filtered.map((node) => (
                                    <div
                                        key={node.id}
                                        onClick={() => setManaging(node)}
                                        className={`${CARD_SURFACE} cursor-pointer`}
                                    >
                                        <CardHeader
                                            icon={
                                                <div className="shrink-0 *:size-9 *:border-0 *:bg-transparent [&_img]:size-7 [&_svg]:size-7">
                                                    <OsLogo osInfo={nodeServer(node)?.os_info} />
                                                </div>
                                            }
                                            title={nodeTitle(node, nodeServer(node))}
                                            subtitle={
                                                <span className="font-mono">{node.addr || node.id.slice(0, 12)}</span>
                                            }
                                        >
                                            {activity[node.id] ? (
                                                <Loader2
                                                    className="size-4 animate-spin text-muted-foreground"
                                                    aria-label={activity[node.id]}
                                                />
                                            ) : (
                                                <NodeMenu
                                                    node={node}
                                                    server={nodeServer(node)}
                                                    onAsk={setPending}
                                                    onManage={setManaging}
                                                />
                                            )}
                                        </CardHeader>
                                        <CardBody>
                                            {[
                                                node.leader ? 'Leader' : capitalize(node.role),
                                                node.engine_version && `Docker ${node.engine_version}`,
                                            ]
                                                .filter(Boolean)
                                                .join(' · ')}
                                        </CardBody>
                                        <CardFooter emptyLabel={node.current ? 'this server' : ''}>
                                            <DotLabel
                                                tone={
                                                    node.status === 'ready'
                                                        ? (AVAILABILITY_TONE[node.availability] ?? 'muted')
                                                        : 'danger'
                                                }
                                            >
                                                {capitalize(node.availability)} · {capitalize(node.status || 'unknown')}
                                            </DotLabel>
                                        </CardFooter>
                                    </div>
                                ))}
                                {standalone.map((item) => (
                                    <div key={`standalone-${item.id}`} className={CARD_SURFACE}>
                                        <CardHeader
                                            icon={
                                                <div className="shrink-0 *:size-9 *:border-0 *:bg-transparent [&_img]:size-7 [&_svg]:size-7">
                                                    <OsLogo osInfo={item.os_info} />
                                                </div>
                                            }
                                            title={item.name}
                                            subtitle={<span className="font-mono">{item.host}</span>}
                                        >
                                            {standaloneMenu(item)}
                                        </CardHeader>
                                        <CardBody>Not part of a Swarm cluster</CardBody>
                                        <CardFooter emptyLabel="">
                                            <DotLabel tone="muted">Standalone</DotLabel>
                                        </CardFooter>
                                    </div>
                                ))}
                            </ViewGrid>
                        ) : (
                            <DataTable
                                storageKey="swarm-nodes"
                                head={
                                    <>
                                        <Th first>Node</Th>
                                        <Th width={120}>Role</Th>
                                        <Th width={130}>Availability</Th>
                                        <Th width={130}>Status</Th>
                                        <Th width={120} className="max-lg:hidden">
                                            Engine
                                        </Th>
                                        <Th className="max-xl:hidden">Labels</Th>
                                        <Th align="right" width={64}>
                                            Actions
                                        </Th>
                                    </>
                                }
                                footer={<PaginationFooter pagination={pagination} noun="node" />}
                            >
                                {pagination.paged.map((node) => (
                                    <Tr key={node.id} onClick={() => setManaging(node)}>
                                        <Td first>
                                            <CellTitle
                                                icon={<OsLogo osInfo={nodeServer(node)?.os_info} />}
                                                title={nodeTitle(node, nodeServer(node))}
                                                subtitle={node.addr || node.id.slice(0, 12)}
                                                badge={
                                                    node.current && (
                                                        <span className="shrink-0 text-xs text-muted-foreground">
                                                            this server
                                                        </span>
                                                    )
                                                }
                                                mono
                                            />
                                        </Td>
                                        <Td>
                                            <NodeRole node={node} />
                                        </Td>
                                        <Td>
                                            <NodeAvailability node={node} />
                                        </Td>
                                        <Td>
                                            <NodeStatus node={node} />
                                        </Td>
                                        <Td mono muted className="max-lg:hidden">
                                            {node.engine_version || '—'}
                                        </Td>
                                        <Td mono muted className="max-xl:hidden">
                                            {labelText(node) || '—'}
                                        </Td>
                                        <Td align="right">
                                            {activity[node.id] ? (
                                                <Loader2
                                                    className="size-4 animate-spin text-muted-foreground"
                                                    aria-label={activity[node.id]}
                                                />
                                            ) : (
                                                <NodeMenu
                                                    node={node}
                                                    server={nodeServer(node)}
                                                    onAsk={setPending}
                                                    onManage={setManaging}
                                                />
                                            )}
                                        </Td>
                                    </Tr>
                                ))}
                                {standalone.map((item) => (
                                    <Tr key={`standalone-${item.id}`}>
                                        <Td first>
                                            <CellTitle
                                                icon={<OsLogo osInfo={item.os_info} />}
                                                title={item.name}
                                                subtitle={item.host}
                                                mono
                                            />
                                        </Td>
                                        <Td muted>—</Td>
                                        <Td muted>—</Td>
                                        <Td>
                                            <DotLabel tone="muted">Standalone</DotLabel>
                                        </Td>
                                        <Td mono muted className="max-lg:hidden">
                                            —
                                        </Td>
                                        <Td mono muted className="max-xl:hidden">
                                            —
                                        </Td>
                                        <Td align="right">{standaloneMenu(item)}</Td>
                                    </Tr>
                                ))}
                            </DataTable>
                        )}
                    </ListRegion>
                </>
            )}

            {server && <JoinTokensSheet serverId={server.id} open={tokens} onClose={() => setTokens(false)} />}
            <NodeSheet
                node={managing ? (nodes.find((node) => node.id === managing.id) ?? managing) : null}
                server={managing ? nodeServer(managing) : null}
                lastManager={lastManager}
                hasWorkers={nodes.some((node) => node.role === 'worker' && node.server_id === managing?.server_id)}
                busy={managing !== null && busy === managing.id}
                onClose={() => setManaging(null)}
                onUpdate={updateNode}
                onLeave={(item) => setPending({ kind: 'leave', server: item })}
            />
            {joinRequest && (
                <JoinSwarmSheet
                    serverId={joinRequest.server.id}
                    serverName={joinRequest.server.name}
                    managers={managers}
                    initialManagerId={joinRequest.managerId}
                    initialRole={joinRequest.role}
                    open
                    onClose={() => setJoinRequest(null)}
                    onQueued={cluster.track}
                />
            )}
            <JoinSwarmSheet
                candidates={addable}
                managers={servers
                    .filter((item) => item.swarm_role === 'manager')
                    .map(({ id, name, host, os_info }) => ({ id, name, host, os_info }))}
                open={adding}
                onClose={() => setAdding(false)}
                onQueued={cluster.track}
            />
            <ConfirmDialog
                open={moving !== null}
                onClose={() => setMoving(null)}
                onConfirm={confirmMove}
                title={
                    moving?.sourceRole === 'leader'
                        ? `Move cluster leader "${moving.server.name}"`
                        : moving?.sourceRole === 'manager'
                          ? `Move manager "${moving.server.name}"`
                          : moving
                            ? `Move "${moving.server.name}"`
                            : 'Move server'
                }
                description={
                    !moving
                        ? ''
                        : moving.sourceRole === 'leader' && moving.dissolvesCluster
                          ? `${moving.server.name} is the Leader (and only node) of ${moving.sourceClusterName ?? 'its cluster'}. Moving it to ${moving.clusterName} as ${capitalize(moving.role)} will dissolve the current Swarm, stop all Swarm services on it, and join the new cluster.`
                          : moving.sourceRole === 'leader'
                            ? `${moving.server.name} is the Leader of ${moving.sourceClusterName ?? 'its cluster'}. Moving it to ${moving.clusterName} as ${capitalize(moving.role)} will force it out of the current cluster, trigger a leader re-election, and drain its running tasks.`
                            : moving.sourceRole === 'manager'
                              ? `${moving.server.name} is a Manager in ${moving.sourceClusterName ?? 'its cluster'}. Moving it to ${moving.clusterName} as ${capitalize(moving.role)} will remove it from the current cluster's Raft quorum and drain its running tasks.`
                              : `Move ${moving.server.name} from ${moving.sourceClusterName ?? 'its current cluster'} to ${moving.clusterName} as ${capitalize(moving.role)}? It will leave its current cluster and drain its running tasks.`
                }
                typeToConfirm={
                    moving &&
                    (moving.sourceRole === 'leader' || moving.sourceRole === 'manager' || moving.dissolvesCluster)
                        ? moving.server.name
                        : undefined
                }
                confirmLabel={moving?.sourceRole === 'leader' ? 'Move leader' : 'Move'}
            />
            <ConfirmDialog
                open={pending !== null}
                onClose={() => setPending(null)}
                onConfirm={() => cluster.confirm((node) => nodeTitle(node, nodeServer(node)))}
                title={pending ? PENDING_COPY[pending.kind].title : ''}
                description={
                    pending?.kind === 'remove'
                        ? `Remove "${hostname}" from the cluster?`
                        : pending?.kind === 'demote'
                          ? `Do you want to switch ${hostname} to Worker?`
                          : pending?.kind === 'promote'
                            ? `Do you want to switch ${hostname} to Manager?`
                            : pending
                              ? PENDING_COPY[pending.kind].description(pending)
                              : ''
                }
                confirmLabel={pending ? PENDING_COPY[pending.kind].label : 'Confirm'}
            />
        </>
    );
}
