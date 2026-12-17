import dagre from '@dagrejs/dagre';
import {
    Background,
    BackgroundVariant,
    Controls,
    type Edge,
    EdgeLabelRenderer,
    Handle,
    type Node,
    type NodeProps,
    Panel,
    Position,
    ReactFlow,
    ReactFlowProvider,
    useEdgesState,
    useNodesInitialized,
    useNodesState,
    useReactFlow,
} from '@xyflow/react';
import '@xyflow/react/dist/style.css';
import {
    Box,
    Clock,
    Cpu,
    Database,
    DatabaseBackup,
    ExternalLink,
    Globe,
    Grid3x3,
    HardDrive,
    Lock,
    LockOpen,
    type LucideIcon,
    MemoryStick,
    Pencil,
    ScrollText,
    SlidersHorizontal,
    SquareTerminal,
    Timer,
    Trash2,
    X,
} from 'lucide-react';
import { type CSSProperties, type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { describeCron } from '../../lib/cron';
import { swarmBadge } from './swarm/types';
import { cn } from '../../lib/utils';
import { ServiceIcon, type ServiceIconSource } from '../shared/ServiceIcon';
import {
    type ScheduleItem,
    type ServiceBackupItem,
    type ServiceDependency,
    type ServiceKind,
    type ServiceDetail,
    type ServiceDomainItem,
} from './types';
import { formatUptime, useContainerSummary, useNow } from './containerStates';
import { statusToneFor, TONE_DOT } from './serviceStatus';
import { composeVolumes, type ParsedComposeNode, parseComposeServiceNames, pastedCompose } from '../shared/compose';

/* ── Compose parsing ──────────────────────────────────────────────── */

/* ── Nodes ────────────────────────────────────────────────────────── */

const NODE_SHADOW =
    'shadow-[0_1px_2px_rgb(0_0_0/0.05),0_4px_12px_rgb(0_0_0/0.08)] dark:shadow-[0_2px_12px_rgb(0_0_0/0.4)]';

interface ServiceNodeData extends Record<string, unknown> {
    name: string;
    image?: string;
    envCount: number;
    volumes: string[];
    icon: ServiceIconSource;
    composeService: string | null;
    stackStatus: string;
    /** Set for Swarm services: replica count and where tasks may be placed. */
    swarm?: { replicas: string; placement: string };
}

function Uptime({ since }: { since: number }) {
    const now = useNow();
    return (
        <span
            className="ml-auto flex shrink-0 items-center gap-1 tabular-nums"
            title={`Running since ${new Date(since).toLocaleString()}`}
        >
            <Timer className="size-3 shrink-0" aria-hidden="true" />
            {formatUptime(now - since)}
        </span>
    );
}

function Usage({ usage }: { usage: { cpu: string; mem: string; breakdown: string } }) {
    return (
        <>
            <span className="flex shrink-0 items-center gap-1" title={`Live CPU usage\n${usage.breakdown}`}>
                <Cpu className="size-3 shrink-0" />
                {usage.cpu}
            </span>
            <span className="flex min-w-0 items-center gap-1" title={`Live memory usage\n${usage.breakdown}`}>
                <MemoryStick className="size-3 shrink-0" />
                <span className="truncate">{usage.mem}</span>
            </span>
        </>
    );
}

function StatusDot({ status, label }: { status: string; label: string }) {
    return (
        <span
            role="status"
            title={label}
            aria-label={label}
            className={cn('absolute top-3 right-3 size-2 rounded-full', TONE_DOT[statusToneFor(status)])}
        />
    );
}

function ServiceNode({ data, selected }: NodeProps<Node<ServiceNodeData>>) {
    const image = data.image ?? 'no image';
    const { status, statusLabel, since, usage } = useContainerSummary(data.composeService, data.stackStatus);
    const hasMeta = data.envCount > 0 || data.volumes.length > 0 || !!usage;
    return (
        <div
            className={cn(
                'relative w-[260px] overflow-hidden rounded-xl border border-border bg-card transition-[border-color,box-shadow] duration-100',
                NODE_SHADOW,
                selected && 'border-primary/50 shadow-[0_0_0_3px_var(--ring)]',
            )}
        >
            <StatusDot status={status} label={statusLabel} />
            <div className="px-3.5 pt-3 pb-2.5">
                <div className={cn('flex items-center gap-2.5', hasMeta && 'mb-2.5')}>
                    <span className="flex size-10 shrink-0 items-center justify-center text-foreground">
                        <ServiceIcon service={data.icon} className="size-8" />
                    </span>
                    <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                            <p className="truncate text-[13.5px] font-bold text-foreground">{data.name}</p>
                            {data.swarm && (
                                <span
                                    className="shrink-0 rounded bg-primary/10 px-1.5 py-px font-mono text-[10px] font-medium text-primary"
                                    title={`Swarm · ${data.swarm.placement}`}
                                    data-testid="swarm-badge"
                                >
                                    {data.swarm.replicas}
                                </span>
                            )}
                        </div>
                        <p className="mt-0.5 truncate font-mono text-[10px] text-muted-foreground" title={image}>
                            {image}
                        </p>
                    </div>
                </div>

                <div className="flex items-end gap-2.5">
                    <div className="min-w-0 flex-1">
                        {data.envCount > 0 && (
                            <div className="flex items-center gap-[7px]">
                                <SlidersHorizontal size={11} className="text-muted-foreground" />
                                <span className="text-[11px] text-muted-foreground">
                                    {data.envCount} variable{data.envCount > 1 ? 's' : ''}
                                </span>
                            </div>
                        )}
                        {data.volumes.slice(0, 1).map((vol) => (
                            <div key={vol} className="mt-1.5 flex items-center gap-[7px]">
                                <HardDrive size={11} className="text-muted-foreground" />
                                <span className="truncate font-mono text-[10px] text-muted-foreground">{vol}</span>
                            </div>
                        ))}
                        {usage && (
                            <div className="mt-1.5 flex min-w-0 items-center gap-2.5 font-mono text-[10px] text-muted-foreground">
                                <Usage usage={usage} />
                            </div>
                        )}
                    </div>
                    {since !== null && (
                        <div className="shrink-0 font-mono text-[10px] text-muted-foreground">
                            <Uptime since={since} />
                        </div>
                    )}
                </div>
            </div>
            <Handle type="target" position={Position.Left} style={handleStyle('left')} />
            <Handle type="source" position={Position.Right} style={handleStyle('right')} />
        </div>
    );
}

// Nodes cannot be wired by hand, so handles only anchor the edges, flush with the card's border.
function handleStyle(side: 'left' | 'right'): CSSProperties {
    return { opacity: 0, [side]: 0 };
}

/** The card for everything that hangs off a service: domains, cron jobs and backups. */
function AttachmentNode({
    icon: Icon,
    title,
    children,
    footer,
    selected,
    handle,
}: {
    icon: LucideIcon;
    title: ReactNode;
    children: ReactNode;
    footer?: ReactNode;
    selected?: boolean;
    handle: 'source' | 'target';
}) {
    const side = handle === 'source' ? 'right' : 'left';
    return (
        <div
            className={cn(
                'relative w-[260px] cursor-pointer rounded-xl border border-border bg-card transition-[border-color,box-shadow] duration-100 hover:border-muted-foreground/40',
                NODE_SHADOW,
                selected && 'border-primary/50 shadow-[0_0_0_3px_var(--ring)]',
            )}
        >
            <div className="flex h-[56px] items-center gap-2.5 pr-3.5 pl-3">
                <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-muted text-foreground">
                    <Icon className="size-[18px]" strokeWidth={1.75} aria-hidden="true" />
                </span>
                <div className="min-w-0 flex-1">
                    <div className="truncate text-[13px] leading-4 font-bold text-foreground">{title}</div>
                    <div className="mt-1 flex min-w-0 items-center gap-1.5 font-mono text-[10px] leading-4 text-muted-foreground">
                        {children}
                    </div>
                </div>
            </div>
            {footer}
            <Handle
                type={handle}
                position={side === 'right' ? Position.Right : Position.Left}
                style={handleStyle(side)}
            />
        </div>
    );
}

function ScheduleTime({ cron }: { cron: string }) {
    return (
        <div
            className="flex h-[30px] items-center gap-1.5 rounded-b-[11px] border-t border-border bg-muted/50 px-3.5 text-[11px] font-semibold text-foreground"
            title={`Cron: ${cron} (UTC)`}
        >
            <Timer className="size-3 shrink-0 text-muted-foreground" aria-hidden="true" />
            <span className="truncate tabular-nums">{describeCron(cron) ?? cron}</span>
        </div>
    );
}

interface DomainNodeData extends Record<string, unknown> {
    host: string;
    https: boolean;
}

function DomainNode({ data, selected }: NodeProps<Node<DomainNodeData>>) {
    const Protocol = data.https ? Lock : LockOpen;
    return (
        <AttachmentNode
            icon={Globe}
            title={
                <a
                    href={`${data.https ? 'https' : 'http'}://${data.host}`}
                    target="_blank"
                    rel="noreferrer"
                    title={data.host}
                    onClick={(e) => e.stopPropagation()}
                    className="group flex min-w-0 items-center gap-1.5 text-foreground no-underline"
                >
                    <span className="truncate group-hover:underline">{data.host}</span>
                    <ExternalLink className="size-3 shrink-0 text-muted-foreground group-hover:text-foreground" />
                </a>
            }
            selected={selected}
            handle="target"
        >
            <Protocol className="size-3 shrink-0" aria-hidden="true" />
            <span>{data.https ? 'HTTPS' : 'HTTP'}</span>
        </AttachmentNode>
    );
}

function CronNode({ data, selected }: NodeProps<Node<{ name: string; cron: string; target: string | null }>>) {
    const target = data.target ?? 'server host';
    return (
        <AttachmentNode
            icon={Clock}
            title={<span title={data.name}>{data.name}</span>}
            footer={<ScheduleTime cron={data.cron} />}
            selected={selected}
            handle="source"
        >
            <Box className="size-3 shrink-0" aria-hidden="true" />
            <span className="truncate" title={`Runs ${data.target ? 'in' : 'on'} ${target}`}>
                {target}
            </span>
        </AttachmentNode>
    );
}

function BackupNode({ data, selected }: NodeProps<Node<{ name: string; volume: string; cron: string }>>) {
    return (
        <AttachmentNode
            icon={DatabaseBackup}
            title={<span title={data.name}>{data.name}</span>}
            footer={<ScheduleTime cron={data.cron} />}
            selected={selected}
            handle="target"
        >
            <HardDrive className="size-3 shrink-0" aria-hidden="true" />
            <span className="truncate" title={`Volume: ${data.volume}`}>
                {data.volume}
            </span>
        </AttachmentNode>
    );
}

interface DependencyNodeData extends Record<string, unknown> {
    name: string;
    serviceId: number;
    icon: ServiceIconSource;
    kind: ServiceDependency['kind'];
    direction: ServiceDependency['direction'];
    detail: string;
    serverName: string | null;
    status: string;
    envKeys: string[];
    serviceKind: ServiceKind;
}

const KIND_LABEL: Record<ServiceDependency['kind'], string> = {
    internal: 'Internal',
    cross_vps: 'Cross-VPS',
};
const CROSS_VPS_COLOR = '#f59e0b';

function DependencyNode({ data, selected }: NodeProps<Node<DependencyNodeData>>) {
    const cross = data.kind === 'cross_vps';
    const outgoing = data.direction === 'outgoing';
    const statusLabel = data.status.charAt(0).toUpperCase() + data.status.slice(1);
    return (
        <div className="relative w-[260px]">
            <div
                className={cn(
                    'relative w-full overflow-hidden rounded-xl border border-border bg-card transition-[border-color,box-shadow] duration-100 hover:border-muted-foreground/40',
                    NODE_SHADOW,
                    selected && 'border-primary/50 shadow-[0_0_0_3px_var(--ring)]',
                )}
            >
                <StatusDot status={data.status} label={statusLabel} />
                <div className="flex h-[56px] items-center gap-2.5 pr-7 pl-3">
                    <span className="flex size-9 shrink-0 items-center justify-center text-foreground">
                        <ServiceIcon service={data.icon} className="size-7" />
                    </span>
                    <div className="min-w-0 flex-1">
                        <p className="truncate text-[13px] leading-4 font-bold text-foreground" title={data.name}>
                            {data.name}
                        </p>
                        <p className="mt-1 truncate font-mono text-[10px] leading-4 text-muted-foreground">
                            {data.detail || (outgoing ? 'calls' : 'called by')}
                        </p>
                    </div>
                </div>
                <div
                    className="flex h-[30px] items-center gap-1.5 border-t border-border bg-muted/50 px-3.5 text-[11px] font-semibold text-foreground"
                    title={data.serverName ? `Runs on ${data.serverName}` : 'No server'}
                >
                    <span className="truncate">{data.serverName ?? 'No server'}</span>
                    <span
                        className="ml-auto shrink-0 text-[10.5px] font-semibold text-muted-foreground"
                        style={cross ? { color: CROSS_VPS_COLOR } : undefined}
                    >
                        {KIND_LABEL[data.kind]}
                    </span>
                </div>
            </div>
            <Handle type="target" position={Position.Left} style={handleStyle('left')} />
            <Handle type="source" position={Position.Right} style={handleStyle('right')} />
        </div>
    );
}

interface DashedEdgeData extends Record<string, unknown> {
    kind?: ServiceDependency['kind'];
    label?: string;
    title?: string;
}

function DashedEdge({
    sourceX,
    sourceY,
    targetX,
    targetY,
    selected,
    id,
    data,
}: {
    data?: DashedEdgeData;
    sourceX: number;
    sourceY: number;
    targetX: number;
    targetY: number;
    selected?: boolean;
    id: string;
}) {
    const mx = (sourceX + targetX) / 2;
    const path = `M${sourceX} ${sourceY} C${mx} ${sourceY} ${mx} ${targetY} ${targetX} ${targetY}`;
    const cross = data?.kind === 'cross_vps';
    const color = selected ? 'var(--primary)' : cross ? CROSS_VPS_COLOR : 'var(--muted-foreground)';
    const opacity = selected ? 0.9 : cross ? 0.8 : 0.45;
    return (
        <>
            <path d={path} fill="none" stroke="transparent" strokeWidth={14} className="react-flow__edge-interaction" />
            <defs>
                <marker
                    id={`ce-mk-${id}`}
                    markerWidth="7"
                    markerHeight="7"
                    refX="5"
                    refY="3.5"
                    orient="auto"
                    markerUnits="userSpaceOnUse"
                >
                    <path d="M0,0.5 L5.5,3.5 L0,6.5 L1,3.5 Z" fill={color} style={{ opacity }} />
                </marker>
            </defs>
            <path
                d={path}
                fill="none"
                strokeWidth={1.5}
                strokeDasharray="5 4"
                style={{
                    stroke: color,
                    opacity,
                    transition: 'stroke .12s, opacity .12s',
                }}
                markerEnd={`url(#ce-mk-${id})`}
            />
            {data?.label && (
                <EdgeLabelRenderer>
                    <div
                        title={data.title}
                        style={{
                            transform: `translate(-50%, -50%) translate(${mx}px, ${(sourceY + targetY) / 2}px)`,
                            ...(cross ? { color: CROSS_VPS_COLOR, borderColor: CROSS_VPS_COLOR } : undefined),
                        }}
                        className="nodrag nopan pointer-events-auto absolute max-w-[180px] truncate rounded-md border border-border bg-card px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground"
                    >
                        {data.label}
                    </div>
                </EdgeLabelRenderer>
            )}
        </>
    );
}

const nodeTypes = {
    service: ServiceNode,
    domain: DomainNode,
    cron: CronNode,
    backup: BackupNode,
    dependency: DependencyNode,
};
const edgeTypes = { dashed: DashedEdge };

/* ── Graph build + dagre layout ───────────────────────────────────── */

function buildGraph(
    service: ServiceDetail,
    domains: ServiceDomainItem[],
    schedules: ScheduleItem[],
    backups: ServiceBackupItem[],
    dependencies: ServiceDependency[],
): { nodes: Node[]; edges: Edge[] } {
    const parsed = service.kind === 'compose' ? parseComposeServiceNames(pastedCompose(service)) : [];
    const services: ParsedComposeNode[] =
        parsed.length > 0
            ? parsed
            : [
                  {
                      name: service.name,
                      image:
                          service.kind === 'database'
                              ? service.db_kind || 'database'
                              : service.image || service.repo_url || service.kind,
                      dependsOn: [],
                      envCount: 0,
                      volumes: [],
                      ports: [],
                      containerPorts: [],
                  },
              ];

    const nodes: Node[] = [];
    const edges: Edge[] = [];
    const names = new Set(services.map((s) => s.name));
    const edgeKeys = new Set<string>();
    const link = (source: string, target: string, data?: DashedEdgeData) => {
        const key = `${source}->${target}`;
        if (edgeKeys.has(key)) return;
        edgeKeys.add(key);
        edges.push({
            id: `e-${key}`,
            source,
            target,
            type: 'dashed',
            animated: true,
            data,
        });
    };
    const attach = (raw?: string | null) => (raw && names.has(raw) ? raw : services[0].name);

    for (const { dependsOn, ...s } of services) {
        nodes.push({
            id: s.name,
            type: 'service',
            position: { x: 0, y: 0 },
            data: {
                ...s,
                icon: parsed.length > 0 ? { kind: 'compose', name: s.name, image: s.image } : service,
                composeService: parsed.length > 0 ? s.name : null,
                stackStatus: service.status,
                swarm: service.deploy_mode === 'swarm' && parsed.length === 0 ? swarmBadge(service) : undefined,
            },
        });
        dependsOn.filter((d) => names.has(d)).forEach((d) => link(d, s.name));
    }
    domains.forEach((d) => {
        const id = `domain-${d.id}`;
        nodes.push({
            id,
            type: 'domain',
            position: { x: 0, y: 0 },
            data: { host: d.host, https: d.https },
        });
        link(attach(d.service_name), id);
    });
    const volumes = parsed.length > 0 ? composeVolumes(pastedCompose(service), service.id) : [];
    backups.forEach((b) => {
        const id = `backup-${b.id}`;
        nodes.push({
            id,
            type: 'backup',
            position: { x: 0, y: 0 },
            data: {
                name: b.name,
                volume: b.compose_service ?? b.volume_name,
                cron: b.cron_expression,
            },
        });
        link(
            attach(
                b.compose_service ?? volumes.find((v) => v.name === b.volume_name || v.key === b.volume_name)?.service,
            ),
            id,
        );
    });
    schedules.forEach((c) => {
        const id = `cron-${c.id}`;
        nodes.push({
            id,
            type: 'cron',
            position: { x: 0, y: 0 },
            data: { name: c.name, cron: c.cron_expression, target: c.service_name },
        });
        link(id, attach(c.service_name));
    });

    // One card per neighbouring service and direction; every env variable that links them rides on its edge.
    const neighbours = new Map<string, ServiceDependency[]>();
    for (const dep of dependencies) {
        const key = `${dep.direction}-${dep.service_id}`;
        neighbours.set(key, [...(neighbours.get(key) ?? []), dep]);
    }
    for (const [key, deps] of neighbours) {
        const [first] = deps;
        const id = `dependency-${key}`;
        const keys = deps.map((d) => d.env_key);
        nodes.push({
            id,
            type: 'dependency',
            position: { x: 0, y: 0 },
            data: {
                name: first.name,
                serviceId: first.service_id,
                icon: {
                    kind: first.service_kind,
                    name: first.name,
                    db_kind: first.db_kind,
                    image: first.image,
                    repo_url: first.repo_url,
                    template_id: first.template_id,
                    template_logo: first.template_logo,
                    runtime: first.runtime,
                },
                kind: first.kind,
                direction: first.direction,
                detail: first.protocol ?? '',
                serverName: first.server_name,
                status: first.status,
                envKeys: keys,
                serviceKind: first.service_kind,
            },
        });
        const edge: DashedEdgeData = {
            kind: first.kind,
            label: keys.length > 1 ? `${keys[0]} +${keys.length - 1}` : keys[0],
            title: `${KIND_LABEL[first.kind]} · ${keys.join(', ')}`,
        };
        if (first.direction === 'outgoing') link(services[0].name, id, edge);
        else link(id, services[0].name, edge);
    }

    const g = new dagre.graphlib.Graph();
    g.setGraph({
        rankdir: 'LR',
        nodesep: 65,
        ranksep: 160,
        marginx: 50,
        marginy: 50,
    });
    g.setDefaultEdgeLabel(() => ({}));
    const size = (n: Node) => ({
        width: 260,
        height: n.type === 'service' ? 150 : n.type === 'domain' ? 58 : n.type === 'dependency' ? 90 : 88,
    });
    nodes.forEach((n) => g.setNode(n.id, size(n)));
    edges.forEach((e) => g.setEdge(e.source, e.target));
    dagre.layout(g);

    return {
        edges,
        nodes: nodes.map((n) => {
            const pos = g.node(n.id);
            const { width, height } = size(n);
            return {
                ...n,
                position: {
                    x: (pos?.x ?? 0) - width / 2,
                    y: (pos?.y ?? 0) - height / 2,
                },
            };
        }),
    };
}

/* ── Overlays ─────────────────────────────────────────────────────── */

const LEGEND = [
    { icon: Box, label: 'Service' },
    { icon: Globe, label: 'Domain' },
    { icon: DatabaseBackup, label: 'Volume Backup' },
    { icon: Clock, label: 'Schedule' },
];

function Legend({ dependencies }: { dependencies: boolean }) {
    return (
        <div className="absolute top-3 left-4 z-5 flex items-center gap-3 rounded-lg border border-border bg-popover/85 px-3 py-1.5 text-[10.5px] text-muted-foreground backdrop-blur-[8px]">
            {LEGEND.map(({ icon: Icon, label }) => (
                <div key={label} className="flex items-center gap-[5px]">
                    <Icon className="size-3" aria-hidden="true" /> {label}
                </div>
            ))}
            {dependencies && (
                <>
                    <div className="flex items-center gap-[5px]">
                        <span className="w-3 border-t border-dashed border-muted-foreground" aria-hidden="true" />{' '}
                        Internal
                    </div>
                    <div className="flex items-center gap-[5px]" style={{ color: CROSS_VPS_COLOR }}>
                        <span
                            className="w-3 border-t border-dashed"
                            style={{ borderColor: CROSS_VPS_COLOR }}
                            aria-hidden="true"
                        />{' '}
                        Cross-VPS
                    </div>
                </>
            )}
        </div>
    );
}

interface MenuEntry {
    icon: LucideIcon;
    label: string;
    action?: () => void;
    dividerBefore?: boolean;
    destructive?: boolean;
    disabled?: boolean;
}

function ContextMenu({
    x,
    y,
    title,
    items,
    onClose,
}: {
    x: number;
    y: number;
    title: string;
    items: MenuEntry[];
    onClose: () => void;
}) {
    useEffect(() => {
        const onKey = (e: KeyboardEvent) => e.key === 'Escape' && onClose();
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, [onClose]);

    const left = Math.min(Math.max(10, x), window.innerWidth - 240);
    const top = Math.min(Math.max(10, y), window.innerHeight - 310);

    return createPortal(
        <>
            <div
                className="fixed inset-0 z-[999998]"
                onClick={onClose}
                onContextMenu={(e) => {
                    e.preventDefault();
                    onClose();
                }}
            />
            <div
                style={{ position: 'fixed', left, top, zIndex: 999999 }}
                className="w-56 animate-in rounded-xl border border-border bg-popover p-1 shadow-[0_8px_30px_rgb(0_0_0/0.12)] duration-150 select-none zoom-in-95 fade-in dark:shadow-[0_8px_30px_rgb(0_0_0/0.5)]"
            >
                <div className="mb-1 flex items-center justify-between border-b border-border px-2.5 py-2">
                    <span className="truncate text-xs font-bold text-foreground">{title}</span>
                    <button
                        type="button"
                        onClick={onClose}
                        className="cursor-pointer rounded-md p-0.5 text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground"
                    >
                        <X className="size-3.5" />
                    </button>
                </div>
                <div className="flex flex-col gap-0.5">
                    {items.map((entry) => (
                        <div key={entry.label}>
                            {entry.dividerBefore && <div className="my-1 h-px bg-border" />}
                            <button
                                type="button"
                                disabled={entry.disabled}
                                onClick={() => {
                                    entry.action?.();
                                    onClose();
                                }}
                                className={cn(
                                    'flex w-full cursor-pointer items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-xs font-medium transition-colors disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent',
                                    entry.destructive
                                        ? 'text-destructive hover:bg-destructive/10'
                                        : 'text-foreground hover:bg-muted',
                                )}
                            >
                                <entry.icon className="size-3.5 shrink-0" />
                                <span>{entry.label}</span>
                            </button>
                        </div>
                    ))}
                </div>
            </div>
        </>,
        document.body,
    );
}

/* ── Canvas ───────────────────────────────────────────────────────── */

interface ArchitectureCanvasProps {
    service: ServiceDetail;
    domains?: ServiceDomainItem[];
    schedules?: ScheduleItem[];
    backups?: ServiceBackupItem[];
    dependencies?: ServiceDependency[];
    readOnly?: boolean;
    wrapperClassName?: string;
    onSelectNode?: (node: CanvasNode) => void;
    onDeleteNode?: (node: Extract<CanvasNode, { type: 'domain' | 'cron' | 'backup' }>) => void;
    onAddDomain?: (composeService?: string) => void;
    onAddSchedule?: (composeService?: string) => void;
    onAddBackup?: () => void;
    onOpenTerminal?: (composeService?: string) => void;
    onOpenLogs?: () => void;
    onOpenDependencyLogs?: (serviceId: number) => void;
    onOpenDependencyTerminal?: (serviceId: number) => void;
}

export type CanvasNode =
    | {
          type: 'service';
          composeService: string | null;
          name: string;
          image?: string;
      }
    | { type: 'dependency'; serviceId: number; name: string }
    | { type: 'domain' | 'cron' | 'backup'; id: number };

function canvasNode(node: Node): CanvasNode {
    if (node.type === 'service') {
        const { composeService, name, image } = node.data as ServiceNodeData;
        return { type: 'service', composeService, name, image };
    }
    if (node.type === 'dependency') {
        const { serviceId, name } = node.data as DependencyNodeData;
        return { type: 'dependency', serviceId, name };
    }
    // Attachment node ids are `<type>-<record id>`.
    return {
        type: node.type as 'domain' | 'cron' | 'backup',
        id: Number(node.id.slice(node.id.lastIndexOf('-') + 1)),
    };
}

type MenuState = { x: number; y: number; node: Node; title: string };

function CanvasInner({
    service,
    domains = [],
    schedules = [],
    backups = [],
    dependencies = [],
    readOnly = false,
    onSelectNode,
    onDeleteNode,
    onAddDomain,
    onAddSchedule,
    onAddBackup,
    onOpenTerminal,
    onOpenLogs,
    onOpenDependencyLogs,
    onOpenDependencyTerminal,
}: Omit<ArchitectureCanvasProps, 'wrapperClassName'>) {
    const [nodes, setNodes, onNodesChange] = useNodesState<Node>([]);
    const [edges, setEdges, onEdgesChange] = useEdgesState<Edge>([]);
    const { fitView } = useReactFlow();
    const nodesReady = useNodesInitialized();
    const containerRef = useRef<HTMLDivElement>(null);
    const [menu, setMenu] = useState<MenuState | null>(null);
    const [showGrid, setShowGrid] = useState(() => {
        try {
            return localStorage.getItem('service-canvas-grid') !== 'off';
        } catch {
            return true;
        }
    });

    const fittedNodeCount = useRef(0);

    const fitOpts = useMemo(
        () => (readOnly ? { padding: 0.12, minZoom: 0.05, maxZoom: 1 } : { padding: 0.4, minZoom: 0.3, maxZoom: 1.2 }),
        [readOnly],
    );

    const graphKey = JSON.stringify({
        s: [service.name, service.status, service.kind, service.image, pastedCompose(service), service.db_kind],
        i: [service.repo_url, service.template_id, service.template_logo, service.runtime],
        d: domains.map((d) => [d.id, d.host, d.port, d.https, d.service_name]),
        c: schedules.map((c) => [c.id, c.name, c.cron_expression, c.service_name]),
        b: backups.map((b) => [b.id, b.name, b.volume_name, b.cron_expression]),
        p: dependencies.map((d) => [
            d.direction,
            d.service_id,
            d.name,
            d.env_key,
            d.kind,
            d.server_name,
            d.port,
            d.status,
        ]),
    });

    useEffect(() => {
        const g = buildGraph(service, domains, schedules, backups, dependencies);
        // Status changes rebuild the graph, so nodes already on screen keep their position and measured size.
        setNodes((current) => {
            const onScreen = new Map(current.map((n) => [n.id, n]));
            return g.nodes.map((n) => {
                const existing = onScreen.get(n.id);
                return existing ? { ...existing, data: n.data } : n;
            });
        });
        setEdges(g.edges);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [graphKey]);

    useEffect(() => {
        if (!nodesReady || nodes.length === 0 || fittedNodeCount.current === nodes.length) return;
        const t = setTimeout(() => {
            fittedNodeCount.current = nodes.length;
            void fitView(fitOpts);
        }, 80);
        return () => clearTimeout(t);
    }, [nodesReady, nodes.length, fitView, fitOpts]);

    useEffect(() => {
        const el = containerRef.current;
        // The interactive canvas keeps the viewport the user chose; only the thumbnail tracks its box.
        if (!el || !readOnly) return;
        let t: ReturnType<typeof setTimeout>;
        const ro = new ResizeObserver(() => {
            clearTimeout(t);
            t = setTimeout(() => void fitView(fitOpts), 120);
        });
        ro.observe(el);
        return () => {
            clearTimeout(t);
            ro.disconnect();
        };
    }, [readOnly, fitView, fitOpts]);

    const toggleGrid = useCallback(() => {
        setShowGrid((prev) => {
            try {
                localStorage.setItem('service-canvas-grid', prev ? 'off' : 'on');
            } catch {
                // storage unavailable
            }
            return !prev;
        });
    }, []);

    const openMenu = (event: React.MouseEvent, node: Node) => {
        event.preventDefault();
        const title = String(
            (node.data as { name?: string; host?: string }).name ?? (node.data as { host?: string }).host ?? 'Node',
        );
        setMenu({ x: event.clientX, y: event.clientY, node, title });
    };

    const menuItems = (node: Node): MenuEntry[] => {
        const target = canvasNode(node);
        const open = () => onSelectNode?.(target);
        if (target.type === 'dependency') {
            const dependency = dependencies.find((d) => d.service_id === target.serviceId);
            const running = ['running', 'active', 'healthy', 'up'].includes((dependency?.status ?? '').toLowerCase());
            return [
                { icon: ExternalLink, label: 'Open Service', action: open },
                {
                    icon: ScrollText,
                    label: 'View Logs',
                    action: () => onOpenDependencyLogs?.(target.serviceId),
                    disabled: !onOpenDependencyLogs || !dependency?.server_id,
                    dividerBefore: true,
                },
                {
                    icon: SquareTerminal,
                    label: 'Open Terminal',
                    action: () => onOpenDependencyTerminal?.(target.serviceId),
                    disabled: !onOpenDependencyTerminal || !dependency?.server_id || !running,
                },
            ];
        }
        if (target.type !== 'service') {
            const label = {
                domain: 'Edit Domain',
                cron: 'Edit Schedule',
                backup: 'Edit Backup',
            }[target.type];
            const items: MenuEntry[] = [{ icon: Pencil, label, action: open }];
            if (onDeleteNode) {
                items.push({
                    icon: Trash2,
                    label: 'Delete',
                    action: () => onDeleteNode(target),
                    dividerBefore: true,
                    destructive: true,
                });
            }
            return items;
        }
        const composeService = target.composeService ?? undefined;
        const items: MenuEntry[] = [{ icon: Box, label: 'Details', action: open }];
        if (service.kind !== 'database' && onAddDomain)
            items.push({
                icon: Globe,
                label: 'New Domain',
                action: () => onAddDomain(composeService),
            });
        if (service.kind !== 'database' && onAddSchedule)
            items.push({
                icon: Clock,
                label: 'New Schedule',
                action: () => onAddSchedule(composeService),
            });
        if (onAddBackup)
            items.push({
                icon: Database,
                label: 'New Volume Backup',
                action: onAddBackup,
            });
        if (onOpenTerminal)
            items.push({
                icon: SquareTerminal,
                label: 'Terminal',
                action: () => onOpenTerminal(composeService),
                dividerBefore: true,
            });
        if (onOpenLogs)
            items.push({
                icon: ScrollText,
                label: 'Live Container Logs',
                action: onOpenLogs,
            });
        return items;
    };

    return (
        <div ref={containerRef} className="relative size-full">
            <ReactFlow
                nodes={nodes}
                edges={nodesReady ? edges : []}
                nodeTypes={nodeTypes}
                edgeTypes={edgeTypes}
                onNodesChange={onNodesChange}
                onEdgesChange={onEdgesChange}
                onNodeContextMenu={readOnly ? undefined : openMenu}
                onNodeClick={readOnly ? undefined : (_, node) => onSelectNode?.(canvasNode(node))}
                nodesConnectable={false}
                nodesDraggable={!readOnly}
                elementsSelectable={!readOnly}
                panOnDrag={!readOnly}
                zoomOnScroll={!readOnly}
                zoomOnDoubleClick={!readOnly}
                fitView
                fitViewOptions={fitOpts}
                minZoom={readOnly ? 0.05 : 0.2}
                maxZoom={2}
                proOptions={{ hideAttribution: true }}
                className={cn(
                    'bg-[color-mix(in_srgb,var(--foreground)_3.5%,var(--background))] [&_.react-flow__controls]:overflow-hidden [&_.react-flow__controls]:rounded-lg',
                    readOnly ? 'bg-transparent' : '[&_.react-flow__node]:cursor-pointer',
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
                {!readOnly && showGrid && <Background variant={BackgroundVariant.Lines} gap={40} lineWidth={0.6} />}
                {!readOnly && (
                    <>
                        <Controls position="bottom-right" showInteractive={false} />
                        <Panel position="top-right">
                            <button
                                type="button"
                                onClick={toggleGrid}
                                aria-pressed={showGrid}
                                title={showGrid ? 'Hide grid' : 'Show grid'}
                                className={cn(
                                    'flex size-8 cursor-pointer items-center justify-center rounded-lg border bg-card shadow-sm transition-colors',
                                    showGrid
                                        ? 'border-primary/40 text-foreground'
                                        : 'border-border text-muted-foreground hover:bg-accent hover:text-foreground',
                                )}
                            >
                                <Grid3x3 className="size-4" />
                            </button>
                        </Panel>
                        <Legend dependencies={dependencies.length > 0} />
                    </>
                )}
            </ReactFlow>

            {menu && (
                <ContextMenu
                    x={menu.x}
                    y={menu.y}
                    title={menu.title}
                    items={menuItems(menu.node)}
                    onClose={() => setMenu(null)}
                />
            )}
        </div>
    );
}

export function ArchitectureCanvas({ wrapperClassName, ...props }: ArchitectureCanvasProps) {
    return (
        <div
            className={cn(
                'overflow-hidden rounded-[14px] border border-border bg-background',
                wrapperClassName ?? 'h-[calc(100dvh_-_240px)] min-h-[420px]',
            )}
        >
            <ReactFlowProvider>
                <CanvasInner {...props} />
            </ReactFlowProvider>
        </div>
    );
}
