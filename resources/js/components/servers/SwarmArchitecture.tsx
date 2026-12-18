import dagre from '@dagrejs/dagre';
import {
    Background,
    BackgroundVariant,
    Controls,
    type Edge,
    Handle,
    MarkerType,
    type Node,
    type NodeProps,
    Position,
    ReactFlow,
    ReactFlowProvider,
    useNodesInitialized,
    useReactFlow,
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import { Box, Crown, Layers, ShieldCheck, type LucideIcon } from 'lucide-react';
import { type CSSProperties, useEffect, useMemo } from 'react';
import { cn } from '../../lib/utils';
import { Tooltip } from '../ui/tooltip';
import { OsLogo } from '../OsLogo';
import { AVAILABILITY_TONE, type DotTone } from './swarmShared';
import type { SwarmNode, SwarmOverview } from './swarmTypes';

const NODE_SHADOW =
    'shadow-[0_1px_2px_rgb(0_0_0/0.05),0_4px_12px_rgb(0_0_0/0.08)] dark:shadow-[0_2px_12px_rgb(0_0_0/0.4)]';
const CARD = `rounded-xl border bg-card text-card-foreground ${NODE_SHADOW}`;
const HANDLE = '!size-2 !border-0 !bg-foreground/50';
const EDGE_COLOR = 'color-mix(in srgb, var(--foreground) 45%, transparent)';
const DOT: Record<DotTone, string> = {
    success: 'bg-emerald-500',
    danger: 'bg-rose-500',
    warning: 'bg-amber-500',
    info: 'bg-sky-500',
    muted: 'bg-muted-foreground/50',
};

const capitalize = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

interface ClusterData extends Record<string, unknown> {
    overlay: string;
    managers: number;
    quorum: number;
    total: number;
    reachable: number;
}

interface MemberData extends Record<string, unknown> {
    node: SwarmNode;
    osInfo?: string | null;
}

function nodeTone(node: SwarmNode): DotTone {
    return node.status === 'ready' ? (AVAILABILITY_TONE[node.availability] ?? 'muted') : 'danger';
}

function ClusterNode({ data }: NodeProps<Node<ClusterData>>) {
    return (
        <div className={cn(CARD, 'w-[240px] border-border px-3 py-2.5')}>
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
            <Handle type="source" position={Position.Bottom} className={HANDLE} />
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

function MemberNode({ data }: NodeProps<Node<MemberData>>) {
    const { node, osInfo } = data;
    const manager = node.role === 'manager';
    const labelCount = Object.keys(node.labels ?? {}).length;
    const details = [
        roleOf(node).label,
        node.reachability && capitalize(node.reachability),
        labelCount > 0 && `${labelCount} ${labelCount === 1 ? 'label' : 'labels'}`,
    ].filter(Boolean);
    return (
        <div
            className={cn(
                CARD,
                'w-[260px] cursor-pointer border-border px-3.5 pt-3 pb-2.5 transition-colors hover:border-foreground/30',
            )}
        >
            <Handle type="target" position={Position.Top} className={HANDLE} />
            <div className="flex items-center gap-2.5">
                <div className="shrink-0 *:size-8 *:border-0 *:bg-transparent [&_img]:size-6 [&_svg]:size-6">
                    <OsLogo osInfo={osInfo} />
                </div>
                <div className="min-w-0 flex-1">
                    <div className="flex items-center gap-1.5">
                        <span className="truncate text-sm font-medium">{node.hostname || node.id.slice(0, 12)}</span>
                        <RoleIcon node={node} />
                    </div>
                    <div className="truncate font-mono text-xs text-muted-foreground">
                        {node.addr || node.id.slice(0, 12)}
                        {node.engine_version && ` · ${node.engine_version}`}
                    </div>
                </div>
                <Tooltip content={`${capitalize(node.availability)} · ${capitalize(node.status || 'unknown')}`}>
                    <span className="-m-1.5 shrink-0 self-start p-1.5">
                        <span className={cn('block size-2 rounded-full', DOT[nodeTone(node)])} />
                    </span>
                </Tooltip>
            </div>
            <div className="mt-2.5 flex items-center gap-1.5 text-[11px] text-muted-foreground">
                <span className="truncate">{details.join(' · ')}</span>
            </div>
            {manager && <Handle type="source" position={Position.Bottom} className={HANDLE} />}
        </div>
    );
}

const nodeTypes = { cluster: ClusterNode, member: MemberNode };

const SIZE = { cluster: { w: 240, h: 84 }, member: { w: 260, h: 92 } };

function buildGraph(
    overview: SwarmOverview,
    nodes: SwarmNode[],
    osInfo: (node: SwarmNode) => string | null | undefined,
): { nodes: Node[]; edges: Edge[] } {
    // Nodes of one cluster share the manager server that answers for them; "All" lists several clusters.
    const groups = new Map<string, SwarmNode[]>();
    for (const node of nodes) {
        const key = String(node.server_id ?? 'cluster');
        groups.set(key, [...(groups.get(key) ?? []), node]);
    }
    const multiple = groups.size > 1;
    const roots: Node<ClusterData>[] = [];
    const members: Node<MemberData>[] = [];
    const links: Pick<Edge, 'id' | 'source' | 'target'>[] = [];

    for (const [key, group] of groups) {
        const managers = group.filter((node) => node.role === 'manager');
        const workers = group.filter((node) => node.role !== 'manager');
        const rootId = multiple ? `cluster-${key}` : 'cluster';
        const leader = managers.find((m) => m.leader) ?? managers[0];
        roots.push({
            id: rootId,
            type: 'cluster',
            position: { x: 0, y: 0 },
            data: {
                overlay: 'openoxide-swarm',
                managers: multiple ? managers.length : overview.status.managers || managers.length,
                quorum: Math.floor(managers.length / 2) + 1,
                total: multiple ? group.length : overview.status.nodes || group.length,
                reachable: managers.filter((node) => node.status === 'ready').length,
            },
        });
        for (const node of [...managers, ...workers]) {
            members.push({
                id: node.id,
                type: 'member',
                position: { x: 0, y: 0 },
                data: { node, osInfo: osInfo(node) },
            });
        }
        links.push(
            ...managers.map((node) => ({ id: `${rootId}-${node.id}`, source: rootId, target: node.id })),
            ...workers.map((node) => ({
                id: `${leader?.id ?? rootId}-${node.id}`,
                source: leader?.id ?? rootId,
                target: node.id,
            })),
        );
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
    const root = roots;

    const graph = new dagre.graphlib.Graph();
    graph.setGraph({ rankdir: 'TB', nodesep: 40, ranksep: 110 });
    graph.setDefaultEdgeLabel(() => ({}));
    for (const node of [...root, ...members]) {
        const size = node.type === 'cluster' ? SIZE.cluster : SIZE.member;
        graph.setNode(node.id, { width: size.w, height: size.h });
    }
    for (const edge of edges) graph.setEdge(edge.source, edge.target);
    dagre.layout(graph);

    return {
        nodes: [...root, ...members].map((node) => {
            const size = node.type === 'cluster' ? SIZE.cluster : SIZE.member;
            const { x, y } = graph.node(node.id);
            return { ...node, position: { x: x - size.w / 2, y: y - size.h / 2 } };
        }),
        edges,
    };
}

function Canvas({
    overview,
    nodes,
    osInfo,
    onSelectNode,
}: {
    overview: SwarmOverview;
    nodes: SwarmNode[];
    osInfo: (node: SwarmNode) => string | null | undefined;
    onSelectNode: (node: SwarmNode) => void;
}) {
    const graph = useMemo(() => buildGraph(overview, nodes, osInfo), [overview, nodes, osInfo]);
    const { fitView } = useReactFlow();
    const ready = useNodesInitialized();

    useEffect(() => {
        if (ready) void fitView({ padding: 0.2, maxZoom: 1, duration: 200 });
    }, [ready, graph, fitView]);

    return (
        <ReactFlow
            nodes={graph.nodes}
            edges={graph.edges}
            nodeTypes={nodeTypes}
            onNodeClick={(_, node) => {
                const member = (node.data as Partial<MemberData>).node;
                if (member) onSelectNode(member);
            }}
            nodesConnectable={false}
            nodesDraggable={false}
            fitView
            fitViewOptions={{ padding: 0.2, maxZoom: 1 }}
            minZoom={0.2}
            maxZoom={2}
            proOptions={{ hideAttribution: true }}
            className="bg-[color-mix(in_srgb,var(--foreground)_3.5%,var(--background))] [&_.react-flow__controls]:overflow-hidden [&_.react-flow__controls]:rounded-lg [&_.react-flow__node-member]:cursor-pointer"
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
        </ReactFlow>
    );
}

export function SwarmArchitecture(props: {
    overview: SwarmOverview;
    nodes: SwarmNode[];
    osInfo: (node: SwarmNode) => string | null | undefined;
    onSelectNode: (node: SwarmNode) => void;
}) {
    return (
        <div className="relative h-[calc(100dvh_-_260px)] min-h-[420px] overflow-hidden rounded-[14px] border border-border bg-background">
            <ReactFlowProvider>
                <Canvas {...props} />
            </ReactFlowProvider>
        </div>
    );
}
