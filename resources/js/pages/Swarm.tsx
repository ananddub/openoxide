import { Head, router } from '@inertiajs/react';
import { Box, Globe, KeyRound, Layers, Loader2, LogIn, LogOut, RefreshCw, ShieldCheck, Users } from 'lucide-react';
import { useMemo, useState } from 'react';
import {
    ClearFilters,
    ConfirmDialog,
    FilterMenu,
    ListRegion,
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
    labelText,
    useSwarmCluster,
    type SwarmClusterRef,
} from '../components/servers/swarmShared';
import type { SwarmManagerServer, SwarmNode } from '../components/servers/swarmTypes';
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
    return (
        (node.current ? servers.find((item) => item.id === (node.server_id ?? selectedServerId)) : undefined) ??
        servers.find((item) => item.host === addr) ??
        servers.find((item) => item.public_ip === addr) ??
        servers.find((item) => item.name.toLowerCase() === hostname)
    );
}

export default function Swarm({
    servers,
    selectedServerId,
    allServers = false,
    clusters = [],
}: {
    servers: ServerItem[];
    selectedServerId: number | null;
    allServers?: boolean;
    clusters?: SwarmClusterRef[];
}) {
    const server = allServers ? null : (servers.find((item) => item.id === selectedServerId) ?? null);
    const cluster = useSwarmCluster(server?.id, allServers ? clusters : undefined);
    const { overview, error, loading, busy, pending, setPending, refresh, updateNode, working, lastManager } = cluster;
    const [view, setView] = useViewMode<ArchitectureViewMode>('swarm-nodes', 'grid', ['grid', 'list', 'architecture']);
    const [search, setSearch] = useState('');
    const [role, setRole] = useState('all');
    const [availability, setAvailability] = useState('all');
    const [managing, setManaging] = useState<SwarmNode | null>(null);
    const [joining, setJoining] = useState(false);
    const [tokens, setTokens] = useState(false);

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
    const pagination = usePagination(filtered, 'swarm-nodes');
    const filtering = role !== 'all' || availability !== 'all' || search !== '';

    const managers: SwarmManagerServer[] = servers
        .filter((item) => item.swarm_role === 'manager' && item.id !== server?.id)
        .map(({ id, name, host }) => ({ id, name, host }));
    const serverOptions = [
        allOption('all', 'All servers', Globe),
        ...servers.map((item) => ({
            value: String(item.id),
            label: item.name,
            detail: serverDetail(item),
            icon: <ServerOptionIcon server={item} />,
        })),
    ];

    const nodeOsInfo = (node: SwarmNode) => findNodeServer(servers, node, selectedServerId)?.os_info;

    const select = (id: string) =>
        router.get('/swarm', { server: id }, { preserveState: true, preserveScroll: true, replace: true });

    const hostname = pending?.kind === 'remove' ? pending.node.hostname : server?.name;
    const summary = allServers
        ? status?.active
            ? `${overview?.clusters ?? clusters.length} ${overview?.clusters === 1 ? 'cluster' : 'clusters'} · ${status.nodes || nodes.length} nodes · ${status.managers} managers`
            : 'Cluster nodes, join tokens and availability across your servers.'
        : status?.active
          ? `${status.nodes || nodes.length} nodes · ${status.managers} managers${status.node_addr ? ` · ${status.node_addr}` : ''}`
          : 'Cluster nodes, join tokens and availability across your servers.';

    const actions = server && (
        <>
            {status?.manager && (
                <button type="button" className={OUTLINE_ACTION} onClick={() => setTokens(true)}>
                    <KeyRound className="size-3.5" />
                    Join Tokens
                </button>
            )}
            {status && !status.active && (
                <>
                    <button
                        type="button"
                        className={OUTLINE_ACTION}
                        disabled={working}
                        onClick={() => setJoining(true)}
                    >
                        <LogIn className="size-3.5" />
                        Join Cluster
                    </button>
                    <button
                        type="button"
                        className={PRIMARY_ACTION}
                        disabled={working}
                        onClick={() => setPending({ kind: 'init' })}
                    >
                        {working ? <Loader2 className="size-3.5 animate-spin" /> : <Layers className="size-3.5" />}
                        Init Swarm
                    </button>
                </>
            )}
            {status?.active && (
                <button
                    type="button"
                    className={OUTLINE_ACTION}
                    disabled={working}
                    onClick={() => setPending({ kind: 'leave' })}
                >
                    {working ? <Loader2 className="size-3.5 animate-spin" /> : <LogOut className="size-3.5" />}
                    Leave Swarm
                </button>
            )}
        </>
    );

    return (
        <>
            <Head title="Swarm" />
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
                                <ToolbarButton icon={RefreshCw} label="Refresh" onClick={refresh} disabled={loading} />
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
                        ) : !status.active ? (
                            <TableEmpty
                                icon={<Layers className="size-8" />}
                                title={
                                    allServers ? 'No Swarm clusters yet' : `${server?.name} is a standalone Docker host`
                                }
                                hint="Initialize a Swarm or join an existing cluster to manage nodes and deploy stacks across servers."
                            />
                        ) : nodes.length === 0 ? (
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
                        ) : filtered.length === 0 ? (
                            <TableEmpty title="No nodes match your filters" />
                        ) : view === 'architecture' && overview ? (
                            <SwarmArchitecture
                                overview={overview}
                                nodes={filtered}
                                osInfo={nodeOsInfo}
                                onSelectNode={setManaging}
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
                                                    <OsLogo osInfo={nodeOsInfo(node)} />
                                                </div>
                                            }
                                            title={node.hostname || node.id}
                                            subtitle={
                                                <span className="font-mono">{node.addr || node.id.slice(0, 12)}</span>
                                            }
                                        >
                                            {busy === node.id ? (
                                                <Loader2 className="size-4 animate-spin text-muted-foreground" />
                                            ) : (
                                                <NodeMenu
                                                    node={node}
                                                    lastManager={lastManager}
                                                    onUpdate={updateNode}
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
                            </ViewGrid>
                        ) : (
                            <DataTable
                                storageKey="swarm-nodes"
                                head={
                                    <>
                                        <Th first>Node</Th>
                                        <Th width={120}>Role</Th>
                                        <Th width={130}>Availability</Th>
                                        <Th width={110}>Status</Th>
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
                                                icon={<OsLogo osInfo={nodeOsInfo(node)} />}
                                                title={node.hostname || node.id}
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
                                            {busy === node.id ? (
                                                <Loader2 className="size-4 animate-spin text-muted-foreground" />
                                            ) : (
                                                <NodeMenu
                                                    node={node}
                                                    lastManager={lastManager}
                                                    onUpdate={updateNode}
                                                    onAsk={setPending}
                                                    onManage={setManaging}
                                                />
                                            )}
                                        </Td>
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
                onConfirm={cluster.confirm}
                title={pending ? PENDING_COPY[pending.kind].title : ''}
                description={pending ? PENDING_COPY[pending.kind].description(pending) : ''}
                confirmLabel={pending ? PENDING_COPY[pending.kind].label : 'Confirm'}
                typeToConfirm={pending && ['forceLeave', 'remove'].includes(pending.kind) ? hostname : undefined}
            />
        </>
    );
}
