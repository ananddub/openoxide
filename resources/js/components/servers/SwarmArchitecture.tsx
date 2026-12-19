import {
    Background,
    BackgroundVariant,
    Controls,
    type Edge,
    ConnectionMode,
    Handle,
    MarkerType,
    type Connection,
    type Node,
    type NodeProps,
    type OnConnectEnd,
    Position,
    ReactFlow,
    ReactFlowProvider,
    Panel,
    useConnection,
    useNodeId,
    useNodesInitialized,
    useNodesState,
    useReactFlow,
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import {
    Box,
    Crown,
    Layers,
    Loader2,
    LogIn,
    Pencil,
    RotateCcw,
    ShieldCheck,
    Trash2,
    type LucideIcon,
} from 'lucide-react';
import {
    type CSSProperties,
    createContext,
    useCallback,
    useContext,
    useEffect,
    useMemo,
    useRef,
    useState,
} from 'react';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { CardMenu } from '../ListKit';
import { DropdownMenuItem } from '../ui/dropdown';
import { Tooltip } from '../ui/tooltip';
import { OsLogo } from '../OsLogo';
import { AVAILABILITY_TONE, nodeTitle, type DotTone } from './swarmShared';
import type { Pending } from './swarmShared';
import type { JoinRequest, MoveRequest, NodeChange, StandaloneServer, SwarmNode, SwarmOverview } from './swarmTypes';

const NODE_SHADOW =
    'shadow-[0_1px_2px_rgb(0_0_0/0.05),0_4px_12px_rgb(0_0_0/0.08)] dark:shadow-[0_2px_12px_rgb(0_0_0/0.4)]';
const CARD = `rounded-xl border bg-card text-card-foreground ${NODE_SHADOW}`;
const HANDLE =
    '!size-3 !border-2 !border-card !bg-muted-foreground [&.connectingto:not(.valid)]:!bg-destructive [&.valid]:!bg-foreground';

const ERROR_MS = 400;

interface GraphActions {
    errorId: string | null;
    busy: string | null;
    /** Running operation per card key: a node id, `server:<id>` or `cluster:<managerId>`. */
    activity: Record<string, string>;
    lastManager: boolean;
    /** The cluster's only manager while workers remain, so it cannot be removed. */
    soleManagers: Set<string>;
    update: (node: SwarmNode, change: NodeChange) => void;
    ask: (kind: 'remove' | 'demote', node: SwarmNode) => void;
    edit: (node: SwarmNode) => void;
    /** What dropping the connection being dragged on `handle` of this node would do. */
    hint: (from: End, to: End) => Hint;
    reject: (id: string, reason: string) => void;
    init: (server: StandaloneServer) => void;
    join: (server: StandaloneServer) => void;
}
const ActionsContext = createContext<GraphActions | null>(null);
const EDGE_COLOR = 'color-mix(in srgb, var(--foreground) 45%, transparent)';
const DOT: Record<DotTone, string> = {
    success: 'bg-emerald-500',
    danger: 'bg-rose-500',
    warning: 'bg-amber-500',
    info: 'bg-sky-500',
    muted: 'bg-muted-foreground',
};

function BusyOverlay({ label }: { label?: string }) {
    if (!label) return null;
    return (
        <div
            role="status"
            className="nodrag nopan absolute inset-0 z-20 flex cursor-progress items-center justify-center gap-2 rounded-xl bg-card/80 text-xs font-medium text-foreground backdrop-blur-[1px]"
        >
            <Loader2 className="size-4 animate-spin" />
            {label}
        </div>
    );
}

const capitalize = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

interface ClusterData extends Record<string, unknown> {
    overlay: string;
    managers: number;
    quorum: number;
    total: number;
    reachable: number;
    serverKey: string;
    name: string;
}

interface MemberData extends Record<string, unknown> {
    node: SwarmNode;
    server?: StandaloneServer;
}

type Tier = 'manager' | 'worker';

interface StandaloneData extends Record<string, unknown> {
    server: StandaloneServer;
}

function nodeTone(node: SwarmNode): DotTone {
    return node.status === 'ready' ? (AVAILABILITY_TONE[node.availability] ?? 'muted') : 'danger';
}

interface Hint {
    text: string;
    valid: boolean;
}

/** A connection handle; the role a drop gives follows the handle-to-handle matrix (see `matrixRole`). */
function RoleHandle({ id, position }: { id: 'top' | 'bottom'; position: Position }) {
    const nodeId = useNodeId();
    const hint = useContext(ActionsContext)?.hint;
    const dragged = useConnection((c) =>
        c.inProgress && c.fromHandle && c.toHandle?.nodeId === nodeId && c.toHandle.id === id
            ? `${c.fromHandle.nodeId}|${c.fromHandle.id}`
            : null,
    );
    const [fromId, fromHandle] = dragged?.split('|') ?? [];
    const text =
        dragged && nodeId && hint ? hint({ id: fromId, handle: fromHandle }, { id: nodeId, handle: id }) : null;
    return (
        <Handle id={id} type="source" position={position} className={HANDLE}>
            {text && (
                <span
                    className={cn(
                        'pointer-events-none absolute left-1/2 z-10 -translate-x-1/2 whitespace-nowrap rounded-md border bg-popover px-2 py-1 text-[11px] font-medium text-popover-foreground shadow-md',
                        id === 'top' ? 'bottom-full mb-2' : 'top-full mt-2',
                        text.valid ? 'border-border' : 'border-destructive text-destructive',
                    )}
                >
                    {text.text}
                </span>
            )}
        </Handle>
    );
}

function ClusterNode({ id, data, selected }: NodeProps<Node<ClusterData>>) {
    const actions = useContext(ActionsContext);
    const failed = actions?.errorId === id;
    return (
        <div
            aria-busy={Boolean(actions?.activity[id])}
            className={cn(
                CARD,
                'relative h-[84px] w-[240px] border-border px-3 py-2.5 transition-colors',
                selected && 'border-muted-foreground',
                failed && 'animate-node-shake border-destructive',
            )}
        >
            <BusyOverlay label={actions?.activity[id]} />
            <RoleHandle id="top" position={Position.Top} />
            <div className="flex items-center gap-2.5">
                <Layers className="size-5 shrink-0 text-muted-foreground" />
                <div className="min-w-0">
                    <div className="truncate text-sm font-semibold">Swarm Cluster</div>
                    <div className="truncate font-mono text-xs text-muted-foreground">{data.overlay}</div>
                </div>
            </div>
            <div className="mt-2 text-xs text-muted-foreground">
                {data.total} nodes · {data.reachable}/{data.quorum} quorum
            </div>
            <RoleHandle id="bottom" position={Position.Bottom} />
        </div>
    );
}

function roleOf(node: SwarmNode): { label: string; Icon: LucideIcon } {
    if (node.leader) return { label: 'Leader', Icon: Crown };
    if (node.role === 'manager') return { label: 'Manager', Icon: ShieldCheck };
    return { label: 'Worker', Icon: Box };
}

function RoleIcon({ node }: { node: SwarmNode }) {
    const { label, Icon } = roleOf(node);
    return (
        <Tooltip content={label}>
            <span className="shrink-0">
                <Icon className="size-3.5 shrink-0 text-muted-foreground" aria-label={label} />
            </span>
        </Tooltip>
    );
}

const MORE = 'nodrag nopan absolute top-2 right-2 [&_button]:size-6 [&_button]:cursor-pointer';

function MemberMenu({ node, server, actions }: { node: SwarmNode; server?: StandaloneServer; actions: GraphActions }) {
    const manager = node.role === 'manager';
    const protectedNode = manager && actions.soleManagers.has(node.id);
    const locked = actions.busy === node.id;
    const item = 'gap-2 text-xs';
    return (
        <CardMenu label={nodeTitle(node, server)} className={MORE}>
            <DropdownMenuItem className={item} onClick={() => actions.edit(node)}>
                <Pencil className="size-3.5" /> Edit details
            </DropdownMenuItem>
            <DropdownMenuItem
                variant="destructive"
                className={item}
                disabled={locked}
                onClick={() =>
                    protectedNode ? actions.reject(node.id, reason(node, 'remove')) : actions.ask('remove', node)
                }
            >
                <Trash2 className="size-3.5" /> Remove
            </DropdownMenuItem>
        </CardMenu>
    );
}

function reason(node: SwarmNode, action: 'demote' | 'remove'): string {
    if (action === 'remove')
        return 'Promote another node to manager (or remove workers) before removing the last manager.';
    return node.leader ? 'The leader cannot be demoted' : 'Last manager cannot be demoted';
}

function MemberNode({ id, data }: NodeProps<Node<MemberData>>) {
    const { node, server } = data;
    const actions = useContext(ActionsContext);
    const failed = actions?.errorId === id;
    const activity = actions?.activity[node.id] ?? (server && actions?.activity[`server:${server.id}`]) ?? undefined;
    const labelCount = Object.keys(node.labels ?? {}).length;
    const details = [
        node.leader ? 'Leader' : capitalize(node.role),
        node.status === 'down' && 'Offline',
        node.reachability && capitalize(node.reachability),
        labelCount > 0 && `${labelCount} ${labelCount === 1 ? 'label' : 'labels'}`,
    ].filter(Boolean);
    return (
        <div
            aria-busy={Boolean(activity)}
            className={cn(
                CARD,
                'relative h-[92px] w-[260px] cursor-pointer border-border px-3.5 pt-3 pb-2.5 transition-colors hover:border-muted-foreground',
                failed && 'animate-node-shake border-destructive hover:border-destructive',
            )}
        >
            <BusyOverlay label={activity} />
            {actions && <MemberMenu node={node} server={server} actions={actions} />}
            <RoleHandle id="top" position={Position.Top} />
            <div className="flex items-center gap-2.5">
                <div className="shrink-0 *:size-8 *:border-0 *:bg-transparent [&_img]:size-6 [&_svg]:size-6">
                    <OsLogo osInfo={server?.os_info} />
                </div>
                <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                        <Tooltip content={server && node.hostname !== server.name ? node.hostname : ''}>
                            <span className="truncate text-sm font-medium">{nodeTitle(node, server)}</span>
                        </Tooltip>
                        <RoleIcon node={node} />
                    </div>
                    <div className="truncate font-mono text-xs text-muted-foreground">
                        {node.addr || node.id.slice(0, 12)}
                        {node.engine_version && ` · ${node.engine_version}`}
                    </div>
                </div>
                <Tooltip content={`${capitalize(node.availability)} · ${capitalize(node.status || 'unknown')}`}>
                    <span className="-m-1.5 mr-5 shrink-0 self-start p-1.5">
                        <span className={cn('block size-2 rounded-full', DOT[nodeTone(node)])} />
                    </span>
                </Tooltip>
            </div>
            <div className="mt-2.5 flex items-center justify-between gap-2 text-[11px] text-muted-foreground">
                <span className="truncate">{details.join(' · ')}</span>
            </div>
            <RoleHandle id="bottom" position={Position.Bottom} />
        </div>
    );
}

function StandaloneNode({ id, data }: NodeProps<Node<StandaloneData>>) {
    const { server } = data;
    const actions = useContext(ActionsContext);
    const failed = actions?.errorId === id;
    const activity = actions?.activity[`server:${server.id}`];
    return (
        <div
            aria-busy={Boolean(activity)}
            className={cn(
                CARD,
                'relative h-[84px] w-[240px] border-dashed border-border px-3.5 py-3 transition-colors hover:border-muted-foreground',
                failed && 'animate-node-shake border-destructive hover:border-destructive',
            )}
        >
            <BusyOverlay label={activity} />
            {actions && (
                <CardMenu label={server.name} className={MORE}>
                    <DropdownMenuItem className="gap-2 text-xs" onClick={() => actions.init(server)}>
                        <Layers className="size-3.5" /> Init Swarm
                    </DropdownMenuItem>
                    <DropdownMenuItem className="gap-2 text-xs" onClick={() => actions.join(server)}>
                        <LogIn className="size-3.5" /> Add to cluster
                    </DropdownMenuItem>
                </CardMenu>
            )}
            <RoleHandle id="top" position={Position.Top} />
            <div className="flex items-center gap-2.5">
                <div className="shrink-0 *:size-8 *:border-0 *:bg-transparent [&_img]:size-6 [&_svg]:size-6">
                    <OsLogo osInfo={server.os_info} />
                </div>
                <div className="min-w-0 flex-1 pr-5">
                    <div className="truncate text-sm font-medium">{server.name}</div>
                    <div className="truncate font-mono text-xs text-muted-foreground">{server.host}</div>
                </div>
            </div>
            <div className="mt-2.5 flex items-center gap-1.5 text-[11px] text-muted-foreground">
                <span className="block size-2 rounded-full bg-muted-foreground" />
                Standalone
            </div>
            <RoleHandle id="bottom" position={Position.Bottom} />
        </div>
    );
}

const nodeTypes = {
    cluster: ClusterNode,
    member: MemberNode,
    standalone: StandaloneNode,
    caption: CaptionNode,
};

const SIZE = {
    cluster: { w: 240, h: 84 },
    member: { w: 260, h: 92 },
    standalone: { w: 240, h: 84 },
    caption: { w: 240, h: 20 },
};
const GAP_X = 40;
const GAP_Y = 90;
const CLUSTER_GAP = 120;
const PER_ROW = 4;

function CaptionNode({ data }: NodeProps<Node<{ label: string }>>) {
    return (
        <div className="w-[240px] text-center text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
            {data.label}
        </div>
    );
}

/** Centres `count` boxes of width `w` on `center`, wrapping after PER_ROW; returns each box's top-left x and row. */
function rows(count: number, w: number, center: number): { x: number; row: number }[] {
    return Array.from({ length: count }, (_, index) => {
        const row = Math.floor(index / PER_ROW);
        const inRow = Math.min(PER_ROW, count - row * PER_ROW);
        const width = inRow * w + (inRow - 1) * GAP_X;
        return { x: center - width / 2 + (index % PER_ROW) * (w + GAP_X), row };
    });
}

const rowCount = (count: number) => Math.max(1, Math.ceil(count / PER_ROW));
const rowWidth = (count: number, w: number) => {
    const inRow = Math.min(PER_ROW, count);
    return inRow * w + Math.max(0, inRow - 1) * GAP_X;
};

const POSITIONS_KEY = 'swarm-architecture-positions';
type Positions = Record<string, { x: number; y: number }>;

/** Manual positions only make sense for the exact set of cards and tiers they were saved against. */
type SavedLayout = { layout: string; positions: Positions };
const NO_POSITIONS: Positions = {};

function loadSaved(): SavedLayout {
    try {
        const saved = JSON.parse(localStorage.getItem(POSITIONS_KEY) ?? '{}') as Partial<SavedLayout>;
        if (typeof saved.layout === 'string' && saved.positions)
            return { layout: saved.layout, positions: saved.positions };
    } catch {
        // Unreadable storage falls through to the computed layout.
    }
    return { layout: '', positions: NO_POSITIONS };
}

function saveLayout(saved: SavedLayout) {
    try {
        localStorage.setItem(POSITIONS_KEY, JSON.stringify(saved));
    } catch {
        // Storage may be unavailable (private mode); positions then last for the session only.
    }
}

/** Changes whenever a card appears, disappears, changes cluster or changes tier. */
function layoutKey(placed: Node[]): string {
    return placed
        .map((node) => (node.type === 'member' ? `${node.id}:${(node.data as MemberData).node.role}` : node.id))
        .sort()
        .join('|');
}

function buildGraph(
    overview: SwarmOverview,
    nodes: SwarmNode[],
    nodeServer: (node: SwarmNode) => StandaloneServer | undefined,
    standalone: StandaloneServer[],
): { nodes: Node[]; edges: Edge[] } {
    // Nodes of one cluster share the manager server that answers for them; "All" lists several clusters.
    const byName = (a: SwarmNode, b: SwarmNode) =>
        (a.hostname || '').localeCompare(b.hostname || '') || a.id.localeCompare(b.id);
    const byKey = new Map<string, SwarmNode[]>();
    for (const node of nodes) {
        const key = String(node.server_id ?? 'cluster');
        byKey.set(key, [...(byKey.get(key) ?? []), node]);
    }
    // Sorted so a refresh never reorders clusters or cards, whatever order Docker answers in.
    const groups = new Map(
        [...byKey.entries()]
            .sort(([a], [b]) => a.localeCompare(b, undefined, { numeric: true }))
            .map(([key, group]) => [key, [...group].sort(byName)] as const),
    );
    const multiple = groups.size > 1;
    const placed: Node[] = [];
    const links: Pick<Edge, 'id' | 'source' | 'target' | 'sourceHandle' | 'targetHandle'>[] = [];
    const member = SIZE.member;

    // Each cluster is a centred tree; clusters sit side by side with one fixed gap.
    let cursor = 0;
    for (const [key, group] of groups) {
        const managers = group.filter((node) => node.role === 'manager');
        const leader = managers.find((m) => m.leader) ?? managers[0];
        const workers = group.filter((node) => node.role !== 'manager');
        const width = Math.max(SIZE.cluster.w, rowWidth(managers.length, member.w), rowWidth(workers.length, member.w));
        const center = cursor + width / 2;
        const managerTop = SIZE.cluster.h + GAP_Y;
        const workerTop = managerTop + rowCount(managers.length) * (member.h + GAP_X) - GAP_X + GAP_Y;
        const clusterId = `cluster:${key}`;

        placed.push({
            id: clusterId,
            type: 'cluster',
            position: { x: center - SIZE.cluster.w / 2, y: 0 },
            data: {
                overlay: 'openoxide-swarm',
                managers: multiple ? managers.length : overview.status.managers || managers.length,
                quorum: Math.floor(managers.length / 2) + 1,
                total: multiple ? group.length : overview.status.nodes || group.length,
                reachable: managers.filter((node) => node.status === 'ready').length,
                serverKey: key,
                name: (leader && nodeServer(leader)?.name) || leader?.hostname || 'cluster',
            } satisfies ClusterData,
        });
        const place = (list: SwarmNode[], top: number) =>
            rows(list.length, member.w, center).forEach(({ x, row }, index) => {
                const node = list[index];
                placed.push({
                    id: `node:${key}:${node.id}`,
                    type: 'member',
                    position: { x, y: top + row * (member.h + GAP_X) },
                    data: {
                        node,
                        server: nodeServer(node),
                    } satisfies MemberData,
                });
            });
        place(managers, managerTop);
        place(workers, workerTop);

        links.push(
            ...managers.map((node) => ({
                id: `edge:${key}:${clusterId}>${node.id}`,
                source: clusterId,
                target: `node:${key}:${node.id}`,
                sourceHandle: 'bottom',
                targetHandle: 'top',
            })),
            // Every manager of a swarm manages every worker.
            ...managers.flatMap((manager) =>
                workers.map((worker) => ({
                    id: `edge:${key}:${manager.id}>${worker.id}`,
                    source: `node:${key}:${manager.id}`,
                    target: `node:${key}:${worker.id}`,
                    sourceHandle: 'bottom',
                    targetHandle: 'top',
                })),
            ),
        );
        cursor += width + CLUSTER_GAP;
    }

    const edges: Edge[] = links.map((edge) => ({
        ...edge,
        type: 'smoothstep',
        markerEnd: {
            type: MarkerType.ArrowClosed,
            color: EDGE_COLOR,
            width: 16,
            height: 16,
        },
        style: { stroke: EDGE_COLOR, strokeWidth: 1.75 },
    }));

    // Idle servers get their own centred row below every cluster, never under one manager.
    if (standalone.length > 0) {
        const bottom = placed.reduce(
            (max, node) => Math.max(max, node.position.y + (node.type === 'cluster' ? SIZE.cluster.h : member.h)),
            0,
        );
        const center = placed.length ? (cursor - CLUSTER_GAP) / 2 : 0;
        const top = placed.length ? bottom + GAP_Y + 40 : 0;
        const { w, h } = SIZE.standalone;
        if (placed.length) {
            placed.push({
                id: 'caption:standalone',
                type: 'caption',
                position: { x: center - SIZE.caption.w / 2, y: top - 36 },
                data: { label: 'Standalone servers' },
                draggable: false,
                selectable: false,
                connectable: false,
            });
        }
        const sortedStandalone = [...standalone].sort((a, b) => a.id - b.id);
        rows(sortedStandalone.length, w, center).forEach(({ x, row }, index) => {
            const server = sortedStandalone[index];
            placed.push({
                id: `standalone:${server.id}`,
                type: 'standalone',
                data: { server } satisfies StandaloneData,
                position: { x, y: top + row * (h + GAP_X) },
            });
        });
    }

    return { nodes: placed, edges };
}

type Action =
    | { kind: 'promote' | 'demote'; node: SwarmNode }
    | { kind: 'join'; server: StandaloneServer; managerId: number; role: Tier }
    | {
          kind: 'move';
          server: StandaloneServer;
          managerId: number;
          role: Tier;
          clusterName: string;
          sourceRole: 'leader' | 'manager' | 'worker';
          sourceClusterName?: string;
          dissolvesCluster: boolean;
      }
    | { kind: 'noop'; role: Tier; text?: string }
    | { kind: 'invalid'; reason: string; id: string };

type End = { id: string; handle: string | null };

/**
 * Handle-to-handle matrix (dragged -> dropped on):
 * top->top copies the target's role, top->bottom and bottom->bottom make a Worker, bottom->top a Manager.
 */
function matrixRole(from: string | null, to: string | null, targetRole: Tier): Tier {
    if (to === 'bottom') return 'worker';
    return from === 'bottom' ? 'manager' : targetRole;
}

/** Decide what a link means: `from` is always the dragged node and becomes the role the matrix gives. */
function interpret(nodes: Node[], from: End, to: End, soleManagers: Set<string>): Action {
    const find = (id: string) => nodes.find((node) => node.id === id);
    const a = find(from.id);
    const b = find(to.id);
    const bad = (reason: string, id = to.id): Action => ({
        kind: 'invalid',
        reason,
        id,
    });
    if (!a || !b) return bad('Unknown node');
    if (from.id === to.id) return bad('A node cannot connect to itself');
    if (a.type === 'cluster' && b.type === 'cluster') return bad('Clusters cannot connect to each other');
    if (a.type === 'standalone' && b.type === 'standalone')
        return bad('Standalone servers cannot connect to each other');
    if (a.type === 'cluster') {
        return bad(
            b.type === 'standalone' ? 'Clusters cannot connect to standalone servers' : 'Drag a node onto the cluster',
        );
    }
    if (b.type === 'standalone') return bad('Drag the standalone server onto a cluster or node', from.id);

    const targetRole: Tier =
        b.type === 'cluster' || (b as Node<MemberData>).data.node.role === 'manager' ? 'manager' : 'worker';
    const role = matrixRole(from.handle, to.handle, targetRole);

    if (a.type === 'standalone') {
        const server = (a as Node<StandaloneData>).data.server;
        if (b.type === 'cluster') {
            const managerId = Number((b.data as ClusterData).serverKey);
            return Number.isFinite(managerId)
                ? { kind: 'join', server, managerId, role }
                : bad('Cluster manager unknown');
        }
        const target = (b as Node<MemberData>).data.node;
        if (target.server_id === undefined) return bad('Cluster manager unknown');
        return { kind: 'join', server, managerId: target.server_id, role };
    }

    const { node, server } = (a as Node<MemberData>).data;
    const targetKey =
        b.type === 'cluster' ? (b.data as ClusterData).serverKey : String((b as Node<MemberData>).data.node.server_id);
    if (String(node.server_id ?? 'cluster') !== targetKey) {
        const cluster = find(`cluster:${targetKey}`);
        const managerId = Number(targetKey);
        if (!server || !cluster || !Number.isFinite(managerId))
            return bad('This node is not a registered server', a.id);
        if (soleManagers.has(node.id)) return bad(reason(node, 'remove'), node.id);
        const sourceCluster = find(`cluster:${node.server_id ?? 'cluster'}`);
        const sourceClusterData = sourceCluster?.data as ClusterData | undefined;
        return {
            kind: 'move',
            server,
            managerId,
            role,
            clusterName: (cluster.data as ClusterData).name,
            sourceRole: node.leader ? 'leader' : node.role,
            sourceClusterName: sourceClusterData?.name,
            dissolvesCluster: (sourceClusterData?.total ?? 0) <= 1,
        };
    }
    if (node.role === 'worker' && role === 'worker')
        return { kind: 'noop', role, text: 'Already a Worker in this cluster' };
    if (node.role === role) return { kind: 'noop', role };
    if (role === 'manager') return { kind: 'promote', node };
    return soleManagers.has(node.id) ? bad(reason(node, 'demote'), node.id) : { kind: 'demote', node };
}

/** The short label shown while a link hovers a handle. */
function describe(action: Action): Hint {
    if (action.kind === 'invalid') return { text: action.reason, valid: false };
    if (action.kind === 'noop')
        return {
            text: action.text ?? `Already a ${capitalize(action.role)}`,
            valid: true,
        };
    if (action.kind === 'move') {
        const prefix = action.sourceRole === 'leader' ? 'Move Leader' : 'Move here';
        return { text: `${prefix} as ${capitalize(action.role)}`, valid: true };
    }
    const role = action.kind === 'join' ? action.role : action.kind === 'promote' ? 'manager' : 'worker';
    return { text: `Drop to make ${capitalize(role)}`, valid: true };
}

function Canvas({
    overview,
    nodes,
    standalone,
    nodeServer,
    busy,
    activity,
    lastManager,
    onSelectNode,
    onUpdate,
    onAsk,
    onJoin,
    onMove,
    onInit,
}: SwarmArchitectureProps) {
    const [saved, setSaved] = useState<SavedLayout>(loadSaved);
    const computed = useMemo(
        () => buildGraph(overview, nodes, nodeServer, standalone),
        [overview, nodes, nodeServer, standalone],
    );
    const layout = useMemo(() => layoutKey(computed.nodes), [computed.nodes]);
    const positions = saved.layout === layout ? saved.positions : NO_POSITIONS;
    // User-moved cards keep their spot; only cards never moved follow the computed layout.
    const graph = useMemo(
        () => ({
            edges: computed.edges,
            nodes: computed.nodes.map((node) =>
                positions[node.id] ? { ...node, position: positions[node.id] } : node,
            ),
        }),
        [computed, positions],
    );
    const dragging = useRef(false);
    const [flowNodes, setFlowNodes, onNodesChange] = useNodesState<Node>(graph.nodes);
    useEffect(() => {
        if (dragging.current) return;
        setFlowNodes((current) => {
            const existing = new Map(current.map((node) => [node.id, node]));
            return graph.nodes.map((node) => {
                const prev = existing.get(node.id);
                return prev ? { ...prev, ...node, selected: prev.selected } : node;
            });
        });
    }, [graph.nodes, setFlowNodes]);
    const { fitView } = useReactFlow();
    const ready = useNodesInitialized();
    const fitted = useRef(false);
    const [animateNodes, setAnimateNodes] = useState(false);
    const [errorId, setErrorId] = useState<string | null>(null);
    const timer = useRef<ReturnType<typeof setTimeout>>(undefined);

    useEffect(() => {
        if (!ready || fitted.current) return;
        fitted.current = true;
        void fitView({ padding: 0.2, maxZoom: 1 });
        requestAnimationFrame(() => setAnimateNodes(true));
    }, [ready, fitView]);

    const resetLayout = useCallback(() => {
        const cleared = { layout, positions: NO_POSITIONS };
        setSaved(cleared);
        saveLayout(cleared);
        requestAnimationFrame(() => void fitView({ padding: 0.2, maxZoom: 1, duration: 280 }));
    }, [fitView, layout]);

    // A card joined, left or changed tier: the old hand-placed spots no longer fit, so lay out afresh.
    useEffect(() => {
        if (computed.nodes.length === 0 || saved.layout === layout) return;
        const cleared = { layout, positions: NO_POSITIONS };
        setSaved(cleared);
        saveLayout(cleared);
        if (fitted.current) requestAnimationFrame(() => void fitView({ padding: 0.2, maxZoom: 1, duration: 280 }));
    }, [computed.nodes.length, layout, saved.layout, fitView]);

    useEffect(() => () => clearTimeout(timer.current), []);

    const reject = useCallback((id: string, message: string) => {
        clearTimeout(timer.current);
        setErrorId(null);
        // Next frame so the shake restarts when the same node fails twice in a row.
        requestAnimationFrame(() => setErrorId(id));
        timer.current = setTimeout(() => setErrorId(null), ERROR_MS + 50);
        toast.error(message);
    }, []);

    const soleManagers = useMemo(() => {
        const sole = new Set<string>();
        for (const node of nodes) {
            if (node.role !== 'manager') continue;
            const peers = nodes.filter((other) => other.server_id === node.server_id);
            if (peers.length > 1 && peers.filter((other) => other.role === 'manager').length === 1) sole.add(node.id);
        }
        return sole;
    }, [nodes]);

    const apply = useCallback(
        (action: Action) => {
            if (action.kind === 'invalid') return reject(action.id, action.reason);
            if (action.kind === 'noop') return void toast.info(action.text ?? `Already a ${capitalize(action.role)}`);
            if (action.kind === 'move') {
                return onMove({
                    server: action.server,
                    managerId: action.managerId,
                    role: action.role,
                    clusterName: action.clusterName,
                    sourceRole: action.sourceRole,
                    sourceClusterName: action.sourceClusterName,
                    dissolvesCluster: action.dissolvesCluster,
                });
            }
            if (action.kind === 'join') {
                return onJoin({
                    server: action.server,
                    managerId: action.managerId,
                    role: action.role,
                });
            }
            onAsk(action.kind, action.node);
        },
        [onJoin, onMove, onUpdate, onAsk, reject],
    );

    const check = useCallback(
        (from: End, to: End) => interpret(graph.nodes, from, to, soleManagers),
        [graph.nodes, soleManagers],
    );
    const ends = useCallback(
        (
            c: Pick<Connection, 'source' | 'target'> & {
                sourceHandle?: string | null;
                targetHandle?: string | null;
            },
        ): [End, End] => [
            { id: c.source, handle: c.sourceHandle ?? null },
            { id: c.target, handle: c.targetHandle ?? null },
        ],
        [],
    );

    const onConnect = useCallback((c: Connection) => apply(check(...ends(c))), [apply, check, ends]);

    // A drag that ends on a card also fires a click on it; that must not open the node sheet.
    const connectEndedAt = useRef(0);

    const onConnectEnd: OnConnectEnd = useCallback(
        (_, state) => {
            connectEndedAt.current = Date.now();
            if (!state.toNode || !state.fromNode || state.isValid) return;
            const result = check(
                { id: state.fromNode.id, handle: state.fromHandle?.id ?? null },
                { id: state.toNode.id, handle: state.toHandle?.id ?? null },
            );
            if (result.kind === 'invalid') reject(result.id, result.reason);
        },
        [check, reject],
    );

    const onNodeDragStart = useCallback(() => {
        dragging.current = true;
    }, []);
    const onNodeDragStop = useCallback((_: unknown, __: Node, moved: Node[]) => {
        dragging.current = false;
        setSaved((current) => {
            const next = { layout: current.layout, positions: { ...current.positions } };
            for (const node of moved) next.positions[node.id] = { x: node.position.x, y: node.position.y };
            saveLayout(next);
            return next;
        });
    }, []);

    const actions = useMemo<GraphActions>(
        () => ({
            errorId,
            busy,
            activity,
            lastManager,
            soleManagers,
            update: onUpdate,
            ask: onAsk,
            edit: onSelectNode,
            hint: (from, to) => describe(check(from, to)),
            reject,
            init: onInit,
            join: (server) => onJoin({ server }),
        }),
        [
            errorId,
            busy,
            activity,
            lastManager,
            soleManagers,
            onUpdate,
            onAsk,
            onSelectNode,
            check,
            reject,
            onInit,
            onJoin,
        ],
    );

    return (
        <ActionsContext.Provider value={actions}>
            <ReactFlow
                nodes={flowNodes}
                onNodesChange={onNodesChange}
                onNodeClick={(_, node) =>
                    node.type === 'member' &&
                    Date.now() - connectEndedAt.current > 300 &&
                    onSelectNode((node as Node<MemberData>).data.node)
                }
                edges={graph.edges}
                nodeTypes={nodeTypes}
                connectionMode={ConnectionMode.Loose}
                isValidConnection={(c) => check(...ends(c)).kind !== 'invalid'}
                onConnect={onConnect}
                onNodeDragStart={onNodeDragStart}
                onNodeDragStop={onNodeDragStop}
                onConnectEnd={onConnectEnd}
                connectionLineStyle={{
                    stroke: EDGE_COLOR,
                    strokeWidth: 1.75,
                    strokeDasharray: '5 4',
                }}
                nodesConnectable
                nodesDraggable
                elementsSelectable
                minZoom={0.2}
                maxZoom={2}
                proOptions={{ hideAttribution: true }}
                className={cn(
                    'bg-background [&_.react-flow__controls]:overflow-hidden [&_.react-flow__controls]:rounded-lg [&_.react-flow__node-member]:cursor-pointer [&_.react-flow__node-standalone]:cursor-pointer',
                    animateNodes && 'swarm-flow-animated',
                )}
                style={
                    {
                        '--xy-controls-button-background-color': 'var(--card)',
                        '--xy-controls-button-background-color-hover': 'var(--accent)',
                        '--xy-controls-button-color': 'var(--muted-foreground)',
                        '--xy-controls-button-color-hover': 'var(--foreground)',
                        '--xy-controls-button-border-color': 'var(--border)',
                        '--xy-background-pattern-color': 'color-mix(in srgb, var(--foreground) 18%, transparent)',
                    } as CSSProperties
                }
            >
                <Background variant={BackgroundVariant.Lines} gap={40} lineWidth={0.6} />
                <Controls position="bottom-left" showInteractive={false} />
                <Panel position="top-right">
                    <button
                        type="button"
                        onClick={resetLayout}
                        className="flex cursor-pointer items-center gap-1.5 rounded-lg border border-border bg-card px-2.5 py-1.5 text-xs text-muted-foreground shadow-sm hover:bg-accent hover:text-foreground"
                    >
                        <RotateCcw className="size-3.5" /> Reset layout
                    </button>
                </Panel>
                <ConnectionHint />
            </ReactFlow>
        </ActionsContext.Provider>
    );
}

function Rule({ from, to, result }: { from: string; to: string; result: string }) {
    return (
        <span className="whitespace-nowrap">
            {from} → {to} <span className="font-medium text-foreground">= {result}</span>
        </span>
    );
}

/** While a link is being dragged: the handle-to-handle matrix. */
function ConnectionHint() {
    const dragging = useConnection((c) => c.inProgress);
    if (!dragging) return null;
    return (
        <Panel position="top-center">
            <div className="pointer-events-none rounded-full border border-border bg-popover px-3 py-1 text-xs text-muted-foreground shadow-md">
                <Rule from="top" to="top" result="copies target role" /> ·{' '}
                <Rule from="top" to="bottom" result="Worker" /> · <Rule from="bottom" to="top" result="Manager" /> ·{' '}
                <Rule from="bottom" to="bottom" result="Worker" />
            </div>
        </Panel>
    );
}

interface SwarmArchitectureProps {
    overview: SwarmOverview;
    nodes: SwarmNode[];
    standalone: StandaloneServer[];
    nodeServer: (node: SwarmNode) => StandaloneServer | undefined;
    busy: string | null;
    activity: Record<string, string>;
    lastManager: boolean;
    onSelectNode: (node: SwarmNode) => void;
    onUpdate: (node: SwarmNode, change: NodeChange) => void;
    onAsk: (kind: Extract<Pending['kind'], 'remove' | 'demote' | 'promote'>, node: SwarmNode) => void;
    onJoin: (request: JoinRequest) => void;
    onMove: (request: MoveRequest) => void;
    onInit: (server: StandaloneServer) => void;
}

export function SwarmArchitecture(props: SwarmArchitectureProps) {
    return (
        <div className="relative h-[calc(100dvh_-_260px)] min-h-[420px] overflow-hidden rounded-[14px] border border-border bg-background">
            <ReactFlowProvider>
                <Canvas {...props} />
            </ReactFlowProvider>
        </div>
    );
}
