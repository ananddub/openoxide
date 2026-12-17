import { Dialog as DialogPrimitive } from '@base-ui/react/dialog';
import { Link, router } from '@inertiajs/react';
import {
    Box,
    Eye,
    GitBranch,
    Loader2,
    Plug,
    RefreshCw,
    Rocket,
    Square,
    SquareTerminal,
    Terminal,
    Trash2,
    MoreVertical,
} from 'lucide-react';
import { type ComponentType, type FormEvent, type MouseEvent, useEffect, useMemo, useRef, useState } from 'react';
import { requestId } from '../../lib/requestId';
import { cn } from '../../lib/utils';
import { CARD_SURFACE, CardBody, CardFooter, CardHeader, ConfirmDialog } from '../ListKit';
import { DockerIcon } from '../icons/BrandLogos';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import type { LiveContainer } from '../shared/liveContainers';
import { ServiceIcon } from '../shared/ServiceIcon';
import {
    formatBytes,
    formatContainerMemory,
    formatCpu,
    memoryCap,
    type ServiceStats,
    type ServiceStatsFields,
} from '../shared/serviceStats';
import { UsageRing } from '../shared/UsageRing';
import { useRetained } from '../../hooks/useRetained';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { Tooltip } from '../ui/tooltip';

export type ServiceCardKind = 'app' | 'compose' | 'database';

export interface ServiceCardItem {
    id: number;
    project_id: number;
    environment_id: number | null;
    server_id: number | null;
    name: string;
    kind: ServiceCardKind;
    status: string;
    has_active_deployment: boolean;
    cpu_limit: string | null;
    memory_limit: string | null;
    compose_type: string | null;
    template_id?: string | null;
    template_logo?: string | null;
    runtime?: string | null;
    db_kind: string | null;
    repo_url: string | null;
    branch: string;
    image: string | null;
    compose_yaml: string | null;
    domain: string | null;
    port: number | null;
    created_at?: string;
    updated_at?: string;
}

export type ServiceCardData = ServiceCardItem & ServiceStatsFields;

export interface ServiceCardServer {
    id: number;
    name: string;
    os_info?: string | null;
}

function getStatusFlags(status: string) {
    const s = (status || '').toLowerCase();
    const has = (...terms: string[]) => terms.some((t) => s.includes(t));
    const isStopping = has('stopping', 'cancelling');
    const isStartingOrDeploying = !isStopping && has('restarting', 'starting', 'deploying', 'building', 'loading');
    const isRunning = !isStopping && !isStartingOrDeploying && has('running', 'active', 'healthy', 'up');
    const isStopped = !isStopping && !isStartingOrDeploying && !isRunning;
    return {
        statusKey: s,
        isStopping,
        isStartingOrDeploying,
        isRunning,
        isStopped,
    };
}

function getStatusDotColor(flags: ReturnType<typeof getStatusFlags>): string {
    if (flags.isStopping) return 'bg-orange-500 animate-pulse';
    if (flags.isRunning) return 'bg-emerald-500';
    if (
        flags.statusKey.includes('error') ||
        flags.statusKey.includes('fail') ||
        flags.statusKey.includes('unhealthy') ||
        flags.statusKey.includes('crash')
    ) {
        return 'bg-rose-500';
    }
    if (flags.isStartingOrDeploying) return 'bg-amber-500 animate-pulse';
    return 'bg-muted-foreground/40';
}

function ServiceUsage({
    serviceId,
    stats,
    memoryLimit,
}: {
    serviceId: number | string;
    stats: ServiceStats | null;
    memoryLimit: string | null;
}) {
    const cap = stats ? memoryCap(stats, memoryLimit) : null;
    const memPercent = stats && cap ? (stats.mem_used / cap) * 100 : 0;
    const open = () => router.visit(`/services/${serviceId}`);
    const cpuTip = stats ? (
        <div className="flex items-center gap-1.5 whitespace-nowrap">
            <span className="text-muted-foreground">CPU</span>
            <span className="font-mono tabular-nums">{stats.cpu_percent.toFixed(1)}%</span>
        </div>
    ) : (
        'CPU — no stats'
    );
    const memTip = stats ? (
        <div className="flex items-center gap-1.5 whitespace-nowrap">
            <span className="text-muted-foreground">RAM</span>
            <span className="font-mono tabular-nums">
                {formatBytes(stats.mem_used)}
                {cap ? ` / ${formatBytes(cap)} · ${memPercent.toFixed(0)}%` : ' · no limit'}
            </span>
        </div>
    ) : (
        'Memory — no stats'
    );
    return (
        <div className="flex shrink-0 items-end gap-3">
            <Tooltip content={cpuTip}>
                <div className="pointer-events-auto cursor-pointer" onClick={open}>
                    <UsageRing kind="cpu" percent={stats?.cpu_percent ?? 0} ready={!!stats} />
                </div>
            </Tooltip>
            <Tooltip content={memTip}>
                <div className="pointer-events-auto cursor-pointer" onClick={open}>
                    <UsageRing kind="mem" percent={memPercent} ready={!!stats} />
                </div>
            </Tooltip>
        </div>
    );
}

/** A Compose service as the card shows it; `live` is absent until Docker reports a container for it. */
interface StackItem {
    key: string;
    name: string;
    image?: string;
    live?: LiveContainer;
}

function stackItems(declared: { name: string; image?: string }[], containers: LiveContainer[] | null): StackItem[] {
    if (!containers?.length) return declared.map(({ name, image }) => ({ key: name, name, image }));

    // Declared order keeps the icons in place when live data replaces them.
    const position = (name: string) => declared.findIndex((service) => service.name === name);
    return containers
        .map((live) => {
            const name = live.service ?? live.name;
            return {
                key: live.name,
                name,
                image: declared[position(name)]?.image,
                live,
            };
        })
        .sort((a, b) => position(a.name) - position(b.name));
}

function stackSummary({ name, live }: StackItem): string {
    if (!live) return name;
    const { state, cpu_percent, mem_used, mem_limit } = live;
    const usage =
        mem_used === null
            ? ''
            : ` · CPU ${formatCpu(cpu_percent ?? 0)} · MEM ${formatContainerMemory(mem_used, mem_limit)}`;
    return `${name}: ${state}${usage}`;
}

const STACK_LIMIT = 4;
const STACK_CIRCLE = 'relative flex size-6 shrink-0 items-center justify-center rounded-full bg-muted ring-2 ring-card';

function ContainerStack({
    service,
    items,
    reported,
}: {
    service: ServiceCardItem;
    items: StackItem[];
    reported: boolean;
}) {
    const shown = items.length > STACK_LIMIT ? items.slice(0, STACK_LIMIT - 1) : items;
    const hidden = items.slice(shown.length);
    const running = items.filter((item) => item.live?.state === 'running').length;

    return (
        <Link
            href={`/services/${service.id}`}
            tabIndex={-1}
            aria-label={items.map(stackSummary).join(', ')}
            className="pointer-events-auto flex min-w-0 items-center gap-2"
        >
            <span className="flex shrink-0 -space-x-1.5">
                {shown.map((item) => (
                    <span key={item.key} title={stackSummary(item)} className={STACK_CIRCLE}>
                        {items.length === 1 ? (
                            // A lone container's brand mark would only repeat the header's.
                            <DockerIcon className="size-3.5" />
                        ) : (
                            <ServiceIcon
                                service={
                                    item.name === service.template_id
                                        ? service
                                        : { kind: 'compose', name: item.name, image: item.image }
                                }
                                className="size-3.5"
                            />
                        )}
                    </span>
                ))}
                {hidden.length > 0 && (
                    <span
                        title={hidden.map(stackSummary).join('\n')}
                        className={cn(STACK_CIRCLE, 'font-mono text-[9px] font-semibold text-muted-foreground')}
                    >
                        +{hidden.length}
                    </span>
                )}
            </span>
            <span className="truncate text-[11px] text-muted-foreground">
                {reported && running < items.length
                    ? `${running} of ${items.length} running`
                    : `${items.length} ${items.length === 1 ? 'container' : 'containers'}`}
            </span>
        </Link>
    );
}

function serviceSource(service: ServiceCardItem): {
    Icon: ComponentType<{ className?: string }>;
    text: string;
    mono?: boolean;
} {
    const { kind, repo_url, branch, image, port } = service;
    if (kind === 'app' && repo_url) {
        const repo = repo_url.replace(/^(\w+:\/\/[^/]+\/|[^/]+@[^:]+:)/, '').replace(/\.git$/, '');
        return { Icon: GitBranch, text: `${repo} · ${branch}` };
    }
    if (image) return { Icon: DockerIcon, text: image, mono: true };
    if (kind === 'compose') return { Icon: Box, text: 'No containers' };
    if (port) return { Icon: Plug, text: `Port ${port}` };
    return { Icon: Box, text: 'No source configured' };
}

function ServiceSource({ service }: { service: ServiceCardItem }) {
    const { Icon, text, mono } = serviceSource(service);
    return (
        <Link
            href={`/services/${service.id}`}
            tabIndex={-1}
            className="pointer-events-auto flex min-w-0 items-center gap-2 text-[11px] text-muted-foreground"
        >
            <span className="flex size-6 shrink-0 items-center justify-center">
                <Icon className="size-3.5" />
            </span>
            <span title={text} className={cn('truncate', mono && 'font-mono')}>
                {text}
            </span>
        </Link>
    );
}

export function DeleteServiceDialog({
    isOpen,
    onClose,
    serviceName,
    serviceType,
    onConfirm,
}: {
    isOpen: boolean;
    onClose: () => void;
    serviceName: string;
    serviceType: string;
    onConfirm: () => void;
}) {
    const [confirmText, setConfirmText] = useState('');
    const label = serviceType || 'service';
    const isMatch = confirmText.trim().toLowerCase() === serviceName.trim().toLowerCase();

    const handleOpenChange = (open: boolean) => {
        if (open) return;
        setConfirmText('');
        onClose();
    };

    const handleSubmit = (e: FormEvent) => {
        e.preventDefault();
        if (!isMatch) return;
        onConfirm();
        setConfirmText('');
        onClose();
    };

    return (
        <DialogPrimitive.Root open={isOpen} onOpenChange={handleOpenChange}>
            <DialogPrimitive.Portal>
                <DialogPrimitive.Backdrop className="fixed inset-0 z-50 bg-black/50 backdrop-blur-[2px]" />
                <DialogPrimitive.Popup className="fixed top-1/2 left-1/2 z-50 w-[calc(100%-2rem)] max-w-md -translate-x-1/2 -translate-y-1/2 overflow-hidden rounded-xl border border-border bg-card text-foreground shadow-2xl">
                    <form onSubmit={handleSubmit}>
                        <div className="space-y-4 px-6 py-5">
                            <div>
                                <DialogPrimitive.Title className="text-base font-bold tracking-tight">
                                    Delete {label}?
                                </DialogPrimitive.Title>
                                <DialogPrimitive.Description className="mt-2 text-[13px] leading-relaxed text-muted-foreground">
                                    <span className="font-mono font-medium text-foreground">{serviceName}</span> and its
                                    deployments, containers and configuration will be permanently removed. This can’t be
                                    undone. Data volumes stay on the server.
                                </DialogPrimitive.Description>
                            </div>
                            <div className="space-y-1.5">
                                <label htmlFor="delete-service-confirm" className="block text-xs text-muted-foreground">
                                    Type <span className="font-mono font-medium text-foreground">{serviceName}</span> to
                                    confirm
                                </label>
                                <input
                                    id="delete-service-confirm"
                                    value={confirmText}
                                    onChange={(e) => setConfirmText(e.target.value)}
                                    placeholder={serviceName}
                                    autoComplete="off"
                                    autoCapitalize="off"
                                    spellCheck={false}
                                    autoFocus
                                    className="h-9 w-full rounded-lg border border-input bg-background px-3 font-mono text-[13px] text-foreground outline-none placeholder:text-muted-foreground/50 focus:border-destructive/60 focus:ring-2 focus:ring-destructive/15"
                                />
                            </div>
                        </div>
                        <div className="flex justify-end gap-2 border-t border-border bg-muted/20 px-6 py-3">
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                onClick={() => handleOpenChange(false)}
                                className="h-8 rounded-lg text-[13px] font-medium"
                            >
                                Cancel
                            </Button>
                            <Button
                                type="submit"
                                variant="destructive"
                                size="sm"
                                disabled={!isMatch}
                                className="h-8 gap-1.5 rounded-lg text-[13px] font-medium"
                            >
                                <Trash2 className="size-3.5" />
                                Delete {label}
                            </Button>
                        </div>
                    </form>
                </DialogPrimitive.Popup>
            </DialogPrimitive.Portal>
        </DialogPrimitive.Root>
    );
}

// Only one card action menu may be open at a time.
let activeMenuClose: (() => void) | null = null;

export function ServiceCard({
    service,
    servers,
    stats,
    containers,
    onOpenLogs,
    onOpenTerminal,
    selected = false,
    selecting = false,
    onToggleSelect,
}: {
    service: ServiceCardItem;
    servers: ServiceCardServer[];
    stats: ServiceStats | null;
    containers: LiveContainer[] | null;
    onOpenLogs: (service: ServiceCardItem) => void;
    onOpenTerminal?: (service: ServiceCardData) => void;
    selected?: boolean;
    /** True while any card is selected, which keeps every checkbox visible. */
    selecting?: boolean;
    onToggleSelect?: (service: ServiceCardItem) => void;
}) {
    const [contextMenu, setContextMenu] = useState<{
        x: number;
        y: number;
    } | null>(null);
    const shownMenu = useRetained(contextMenu);
    const [isDeleteDialogOpen, setIsDeleteDialogOpen] = useState(false);
    const [isDeployDialogOpen, setIsDeployDialogOpen] = useState(false);
    const [deployRequestPending, setDeployRequestPending] = useState(false);
    const isDeploying = deployRequestPending || service.has_active_deployment;

    const menuRef = useRef<HTMLDivElement>(null);
    const triggerRef = useRef<HTMLButtonElement>(null);

    useEffect(() => {
        if (!contextMenu) return;
        const close = () => setContextMenu(null);
        activeMenuClose?.();
        activeMenuClose = close;

        const onPointerDown = (e: PointerEvent) => {
            const target = e.target as Node;
            if (menuRef.current?.contains(target) || triggerRef.current?.contains(target)) return;
            close();
            // Swallow the click that finishes this press so an outside click never navigates a card.
            const swallow = (ev: Event) => {
                ev.stopPropagation();
                ev.preventDefault();
            };
            window.addEventListener('click', swallow, { capture: true, once: true });
            setTimeout(() => window.removeEventListener('click', swallow, true), 400);
        };
        const onKeyDown = (e: KeyboardEvent) => e.key === 'Escape' && close();

        window.addEventListener('pointerdown', onPointerDown, true);
        window.addEventListener('keydown', onKeyDown);
        window.addEventListener('scroll', close, true);
        return () => {
            if (activeMenuClose === close) activeMenuClose = null;
            window.removeEventListener('pointerdown', onPointerDown, true);
            window.removeEventListener('keydown', onKeyDown);
            window.removeEventListener('scroll', close, true);
        };
    }, [contextMenu]);

    const declared = useMemo(
        () => (service.kind === 'compose' ? parseComposeServiceNames(pastedCompose(service)) : []),
        [service],
    );
    const stack = service.kind === 'compose' ? stackItems(declared, containers) : [];

    const flags = getStatusFlags(service.status);
    const dotColor = getStatusDotColor(flags);

    const srvServer = servers.find((s) => s.id === service.server_id);
    const isUnassigned = service.server_id === null;
    const serverName = isUnassigned ? 'Pick a server' : srvServer?.name || `Server ${service.server_id}`;

    const subtitle = {
        app: 'Application',
        compose: service.template_id && service.template_id !== service.name ? service.template_id : 'Compose stack',
        database: service.db_kind || 'Database',
    }[service.kind];

    const closeMenu = (e: MouseEvent) => {
        e.preventDefault();
        e.stopPropagation();
        setContextMenu(null);
    };

    const openContextMenu = (e: MouseEvent) => {
        e.preventDefault();
        e.stopPropagation();
        setContextMenu({ x: e.clientX, y: e.clientY });
    };

    const openMenuFromButton = (e: MouseEvent) => {
        e.preventDefault();
        e.stopPropagation();
        const rect = e.currentTarget.getBoundingClientRect();
        setContextMenu({
            x: Math.max(8, Math.min(rect.right - 176, window.innerWidth - 190)),
            y: Math.min(rect.bottom + 4, window.innerHeight - 300),
        });
    };

    const actions = [
        {
            id: 'view',
            label: 'View details',
            Icon: Eye,
            onClick: () => {
                setContextMenu(null);
                router.visit(`/services/${service.id}`);
            },
            disabled: false,
        },
        {
            id: 'restart',
            label: 'Restart',
            Icon: RefreshCw,
            onClick: () => {
                setContextMenu(null);
                router.post(`/services/${service.id}/restart`);
            },
            disabled: flags.isStopped || flags.isStopping || flags.isStartingOrDeploying,
        },
        {
            id: 'stop',
            label: 'Stop',
            Icon: Square,
            onClick: () => {
                setContextMenu(null);
                router.post(`/services/${service.id}/stop`);
            },
            disabled: flags.isStopped || flags.isStopping,
        },
        {
            id: 'deploy',
            label: isDeploying ? 'Deploying...' : 'Deploy',
            Icon: isDeploying ? Loader2 : Rocket,
            onClick: () => {
                setContextMenu(null);
                setIsDeployDialogOpen(true);
            },
            disabled: isDeploying || flags.isStopping,
        },
        {
            id: 'logs',
            label: 'View Logs',
            Icon: Terminal,
            onClick: () => {
                setContextMenu(null);
                onOpenLogs(service);
            },
            disabled: false,
        },
        {
            id: 'terminal',
            label: 'Open Terminal',
            Icon: SquareTerminal,
            onClick: () => {
                setContextMenu(null);
                onOpenTerminal?.(service as ServiceCardData);
            },
            disabled: !onOpenTerminal || flags.isStopped || flags.isStopping || isUnassigned,
        },
    ];

    const serviceTypeLabel =
        service.kind === 'database' ? service.db_kind || 'Database' : service.kind === 'compose' ? 'Compose' : 'App';

    return (
        <>
            <div onContextMenu={openContextMenu} className={cn(CARD_SURFACE, 'cursor-pointer')}>
                <Link
                    href={`/services/${service.id}`}
                    className="absolute inset-0 z-0 rounded-xl"
                    aria-label={`Open ${service.name}`}
                />

                {onToggleSelect && (
                    <div
                        className={cn(
                            'pointer-events-auto absolute top-1 left-1 z-20 flex size-4 items-center justify-center transition-opacity duration-150',
                            selecting || selected
                                ? 'opacity-100'
                                : 'opacity-0 group-focus-within:opacity-100 group-hover:opacity-100',
                        )}
                    >
                        <Checkbox
                            checked={selected}
                            onCheckedChange={() => onToggleSelect(service)}
                            aria-label={`Select ${service.name}`}
                        />
                    </div>
                )}

                <div className="pointer-events-none relative z-10 flex flex-1 flex-col">
                    <CardHeader
                        icon={
                            <div className="flex size-10 shrink-0 items-center justify-center rounded-lg border border-border/60 bg-muted/40 text-foreground">
                                <ServiceIcon service={service} className="size-6" />
                            </div>
                        }
                        title={<span title={service.name}>{service.name}</span>}
                        subtitle={subtitle}
                        className={onToggleSelect ? 'pt-5 pl-5' : undefined}
                    >
                        <div className="flex shrink-0 items-center self-start">
                            <button
                                type="button"
                                ref={triggerRef}
                                onClick={contextMenu ? closeMenu : openMenuFromButton}
                                aria-label={`${service.name} actions`}
                                className="pointer-events-auto -mr-1 flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40"
                            >
                                <MoreVertical className="size-4" />
                            </button>
                        </div>
                    </CardHeader>

                    <CardBody className="flex items-center justify-between gap-3 overflow-visible">
                        <div className="min-w-0 flex-1">
                            {stack.length > 0 ? (
                                <ContainerStack service={service} items={stack} reported={containers !== null} />
                            ) : (
                                <ServiceSource service={service} />
                            )}
                        </div>
                        {!flags.isStopped && (
                            <ServiceUsage serviceId={service.id} stats={stats} memoryLimit={service.memory_limit} />
                        )}
                    </CardBody>

                    <CardFooter at={service.updated_at ?? service.created_at}>
                        <span
                            role="img"
                            title={flags.statusKey || 'idle'}
                            aria-label={flags.statusKey || 'idle'}
                            className={cn('size-1.5 shrink-0 rounded-full', dotColor)}
                        />
                        <span className="truncate">
                            <span className="font-medium text-foreground capitalize">{flags.statusKey || 'idle'}</span>{' '}
                            ·{' '}
                            <span className={cn(isUnassigned && 'text-amber-700 dark:text-amber-400')}>
                                <span title={typeof serverName === 'string' ? serverName : undefined}>
                                    {serverName}
                                </span>
                            </span>
                        </span>
                    </CardFooter>
                </div>
            </div>

            {shownMenu && (
                <div
                    ref={menuRef}
                    data-closed={contextMenu ? undefined : ''}
                    style={{ top: `${shownMenu.y}px`, left: `${shownMenu.x}px` }}
                    className="popup-pop fixed z-50 w-44 rounded-lg bg-popover/95 p-1 text-foreground shadow-md backdrop-blur-md"
                    onClick={(e) => e.stopPropagation()}
                >
                    {actions.map(({ id, label, Icon, onClick, disabled }) => (
                        <button
                            key={id}
                            type="button"
                            disabled={disabled}
                            aria-busy={id === 'deploy' && isDeploying}
                            onClick={onClick}
                            className={cn(
                                'flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium text-foreground transition-colors hover:bg-muted',
                                disabled && 'cursor-not-allowed opacity-40 hover:bg-transparent',
                            )}
                        >
                            <Icon
                                className={cn(
                                    'size-3.5 text-foreground',
                                    id === 'deploy' && isDeploying && 'animate-spin',
                                )}
                            />
                            {label}
                        </button>
                    ))}
                    <div className="my-1 h-px bg-border/60" />
                    <button
                        type="button"
                        onClick={() => {
                            setContextMenu(null);
                            setIsDeleteDialogOpen(true);
                        }}
                        className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium text-destructive transition-colors hover:bg-destructive/10"
                    >
                        <Trash2 className="size-3.5 text-destructive" />
                        Delete
                    </button>
                </div>
            )}

            <DeleteServiceDialog
                isOpen={isDeleteDialogOpen}
                onClose={() => setIsDeleteDialogOpen(false)}
                serviceName={service.name}
                serviceType={serviceTypeLabel}
                onConfirm={() => router.delete(`/services/${service.id}`, { preserveScroll: true })}
            />
            <ConfirmDialog
                open={isDeployDialogOpen}
                onClose={() => setIsDeployDialogOpen(false)}
                onConfirm={() => {
                    setIsDeployDialogOpen(false);
                    setDeployRequestPending(true);
                    router.post(
                        `/services/${service.id}/deploy`,
                        { request_id: requestId() },
                        {
                            preserveScroll: true,
                            onFinish: () => setDeployRequestPending(false),
                        },
                    );
                }}
                title={`Deploy ${service.name}?`}
                description="Starts a new deployment and may restart the running containers."
                confirmLabel="Deploy"
            />
        </>
    );
}
