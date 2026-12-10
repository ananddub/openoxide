import {
    Activity,
    Boxes,
    Cable,
    ChevronDown,
    CircleCheck,
    CircleDashed,
    CircleX,
    Clock,
    Database,
    Gauge,
    GitBranch,
    Globe,
    Loader,
    type LucideIcon,
    Network,
} from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { cn } from '../../lib/utils';
import { formatBytes, formatCpu, memoryCap, statsFromService } from '../shared/serviceStats';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import { ArchitectureCanvas } from './ArchitectureCanvas';
import {
    type DeploymentItem,
    type ScheduleItem,
    type ServiceBackupItem,
    type ServiceDetail,
    type ServiceDomainItem,
    dbInternalPort,
} from './types';
import { LogViewer } from './LogViewer';
import { statusToneFor, TONE_DOT } from './serviceStatus';
import { deploymentTone, TONE_STYLE } from '../../lib/deployment-format';

export interface PreviewRow {
    label: string;
    value: ReactNode;
    icon?: LucideIcon;
}

const ROW_ICONS: Record<string, LucideIcon> = {
    Services: Boxes,
    Status: Activity,
    Domains: Globe,
    Source: GitBranch,
    Created: Clock,
    Engine: Database,
    Port: Cable,
};

function DetailsList({ rows }: { rows: PreviewRow[] }) {
    return (
        <div className="divide-y divide-border/70">
            {rows.map((row) => {
                const RowIcon = row.icon ?? ROW_ICONS[row.label];
                return (
                    <div key={row.label} className="flex items-center justify-between gap-3 py-2 text-xs">
                        <span className="flex shrink-0 items-center gap-2 font-medium text-muted-foreground">
                            {RowIcon && <RowIcon className="size-3.5 shrink-0" />}
                            {row.label}
                        </span>
                        <span className="min-w-0 truncate text-right">{row.value}</span>
                    </div>
                );
            })}
        </div>
    );
}

function StatTile({ label, value, sub }: { label: string; value: string; sub: string }) {
    return (
        <div className="flex min-w-0 flex-col gap-0.5">
            <span className="text-[10px] font-bold tracking-wider text-muted-foreground uppercase">{label}</span>
            <span className="truncate font-mono text-sm font-semibold text-foreground">{value}</span>
            <span className="truncate font-mono text-[11px] text-muted-foreground">{sub}</span>
        </div>
    );
}

function ResourceStrip({ service }: { service: ServiceDetail }) {
    const isRunning = ['RUNNING', 'ACTIVE', 'READY', 'HEALTHY', 'DEPLOYED'].includes(
        (service.status || '').toUpperCase(),
    );
    const stats = isRunning ? statsFromService(service) : null;
    const unapplied =
        !!stats && !!service.memory_limit && service.kind !== 'compose' && !memoryCap(stats, service.memory_limit);

    return (
        <div className="w-full min-w-0">
            <span className="flex items-center gap-1.5 text-[10px] font-bold tracking-wider text-muted-foreground uppercase">
                <Gauge className="size-3.5" />
                Resource usage
            </span>
            <div className="mt-3.5 grid grid-cols-2 gap-x-4 gap-y-4 sm:gap-x-8">
                <StatTile
                    label="CPU"
                    value={stats ? formatCpu(stats.cpu_percent) : '—'}
                    sub={service.cpu_limit ? `limit ${service.cpu_limit} vCPU` : 'no limit'}
                />
                <StatTile
                    label="Memory"
                    value={stats ? formatBytes(stats.mem_used) : '—'}
                    sub={
                        service.memory_limit
                            ? `limit ${service.memory_limit}${unapplied ? ' · redeploy to apply' : ''}`
                            : 'no limit'
                    }
                />
                <StatTile label="Replicas" value={`${service.replicas || 1}x`} sub={isRunning ? 'running' : 'idle'} />
                <StatTile label="Network" value={`:${service.port || 3000}`} sub={isRunning ? 'live' : 'idle'} />
            </div>
            {isRunning && !stats && (
                <p className="mt-3 text-[11px] text-muted-foreground">
                    No measurements yet. Stats appear once the server agent reports this container.
                </p>
            )}
        </div>
    );
}

function formatDuration(started?: string | null, finished?: string | null): string | null {
    if (!started || !finished) return null;
    const a = new Date(started).getTime();
    const b = new Date(finished).getTime();
    if (Number.isNaN(a) || Number.isNaN(b) || b <= a) return null;
    const secs = Math.max(0, Math.round((b - a) / 1000));
    if (secs < 60) return `${secs}s`;
    return `${Math.floor(secs / 60)}m ${String(secs % 60).padStart(2, '0')}s`;
}

function BuildStatusIcon({ status }: { status: string }) {
    const s = (status || '').toUpperCase();
    if (['DONE', 'SUCCESS', 'DEPLOYED', 'HEALTHY'].some((k) => s.includes(k))) {
        return <CircleCheck className="size-[18px] fill-blue-500 text-white" />;
    }
    if (['ERROR', 'FAIL', 'CRASH'].some((k) => s.includes(k))) {
        return <CircleX className="size-[18px] fill-red-500 text-white" />;
    }
    if (['BUILDING', 'DEPLOYING', 'STARTING', 'PENDING', 'QUEUED', 'RUNNING'].some((k) => s.includes(k))) {
        return <Loader className="size-[18px] animate-spin text-amber-700 dark:text-amber-400" />;
    }
    return <CircleDashed className="size-[18px] text-muted-foreground" />;
}

function BuildLogsSection({ deployments }: { deployments: DeploymentItem[] }) {
    const latest = deployments[0] ?? null;
    const tone = latest ? deploymentTone(latest.status) : null;
    const active = tone === 'queued' || tone === 'running';
    const [open, setOpen] = useState(active);
    const seen = useRef({ id: latest?.id, tone });

    // React only to transitions (new deployment or status change) so manual toggles survive polling.
    useEffect(() => {
        const prev = seen.current;
        seen.current = { id: latest?.id, tone };
        if (prev.id === latest?.id && prev.tone === tone) return;
        if (active || tone === 'failed' || tone === 'cancelled') setOpen(true);
        else if (tone === 'success' && prev.id === latest?.id) setOpen(false);
    }, [latest?.id, tone, active]);
    const duration = latest ? formatDuration(latest.started_at || latest.created_at, latest.finished_at) : null;

    return (
        <div className="border-t border-border">
            <button
                type="button"
                onClick={() => setOpen((o) => !o)}
                className={cn(
                    'group flex w-full cursor-pointer items-center gap-3 px-5 py-3.5 text-left transition-colors hover:bg-muted/30',
                    open && 'bg-muted/30',
                )}
            >
                <ChevronDown
                    className={cn(
                        'size-4 shrink-0 text-muted-foreground transition-transform duration-200',
                        !open && '-rotate-90',
                    )}
                />
                <span className="text-sm font-medium text-foreground">Build Logs</span>
                {latest && (
                    <span className="ml-auto flex items-center gap-2.5">
                        {duration && <span className="font-mono text-[13px] text-muted-foreground">{duration}</span>}
                        <BuildStatusIcon status={latest.status} />
                    </span>
                )}
            </button>

            {open && (
                <LogViewer
                    key={latest?.id}
                    logs={latest?.logs}
                    live={latest ? TONE_STYLE[deploymentTone(latest.status)].pulse : false}
                    emptyText="Build logs will appear here after the first deployment."
                    className="border-t border-border"
                    bodyClassName="max-h-[420px]"
                />
            )}
        </div>
    );
}

interface ArchitecturePreviewCardProps {
    service: ServiceDetail;
    domains: ServiceDomainItem[];
    schedules: ScheduleItem[];
    backups: ServiceBackupItem[];
    deployments: DeploymentItem[];
    actions: ReactNode;
    onOpenArchitecture: () => void;
}

export function ArchitecturePreviewCard({
    service,
    domains,
    schedules,
    backups,
    deployments,
    actions,
    onOpenArchitecture,
}: ArchitecturePreviewCardProps) {
    const composeYaml = pastedCompose(service);
    const servicesCount = useMemo(() => {
        if (service.kind === 'compose') {
            const parsed = parseComposeServiceNames(composeYaml);
            return parsed.length > 0 ? parsed.length : 1;
        }
        return 1;
    }, [service.kind, composeYaml]);

    const tone = statusToneFor(service.status);
    const domainHost = domains[0]?.host || '';

    const extraRows: PreviewRow[] =
        service.kind === 'database'
            ? [
                  {
                      label: 'Engine',
                      value: <span className="font-mono text-[13px] capitalize">{service.db_kind || 'postgres'}</span>,
                  },
                  {
                      label: 'Port',
                      value: (
                          <span className="font-mono text-[13px]">
                              {service.external_port || dbInternalPort(service.db_kind)}
                          </span>
                      ),
                  },
              ]
            : [
                  {
                      label: 'Source',
                      value: (
                          <span className="font-mono text-[13px]">
                              {service.repo_url ||
                                  service.image ||
                                  (service.kind === 'compose'
                                      ? 'docker-compose.yml'
                                      : service.build_type || 'No repository')}
                          </span>
                      ),
                  },
                  {
                      label: 'Created',
                      value: (
                          <span className="text-[13px] font-semibold">
                              {service.created_at ? new Date(service.created_at).toLocaleDateString() : 'N/A'}
                          </span>
                      ),
                  },
              ];

    const allRows: PreviewRow[] = [
        {
            label: 'Services',
            value: (
                <span className="font-mono text-[13px]">
                    {servicesCount} service{servicesCount === 1 ? '' : 's'}
                </span>
            ),
        },
        {
            label: 'Status',
            value: (
                <span className="flex w-fit items-center gap-2 text-[13px] font-semibold">
                    <span className={cn('size-2 shrink-0 rounded-full', TONE_DOT[tone])} />
                    {(service.status || 'idle').toUpperCase()}
                </span>
            ),
        },
        {
            label: 'Domains',
            value:
                domains.length > 0 ? (
                    <span className="flex items-center gap-1.5 text-[13px] font-semibold">
                        <span className="truncate">{domainHost}</span>
                        {domains.length > 1 && (
                            <span className="shrink-0 text-xs font-medium text-muted-foreground">
                                +{domains.length - 1} more
                            </span>
                        )}
                    </span>
                ) : (
                    <span className="text-[13px] text-muted-foreground">No domain attached</span>
                ),
        },
        ...extraRows,
    ];

    return (
        <section className="shrink-0 overflow-hidden rounded-xl border border-border bg-card">
            <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border px-5 py-3.5">
                <h3 className="flex items-center gap-2 text-sm font-bold text-foreground">
                    <Network className="size-4 text-primary" />
                    Production Architecture
                </h3>
                {actions}
            </div>

            <div className="grid gap-6 p-4 sm:p-5 lg:grid-cols-[minmax(0,520px)_minmax(0,1fr)]">
                <div
                    role="button"
                    tabIndex={0}
                    onClick={onOpenArchitecture}
                    onKeyDown={(e) => {
                        if (e.key === 'Enter' || e.key === ' ') {
                            e.preventDefault();
                            onOpenArchitecture();
                        }
                    }}
                    aria-label="Open full architecture view"
                    className="group relative flex min-h-[280px] cursor-pointer overflow-hidden rounded-lg border border-border/70 bg-muted/40 transition-[box-shadow] outline-none hover:shadow-md focus-visible:ring-2 focus-visible:ring-ring sm:min-h-[360px]"
                >
                    <div className="pointer-events-none h-full w-full">
                        <ArchitectureCanvas
                            readOnly
                            service={service}
                            domains={domains}
                            schedules={schedules}
                            backups={backups}
                            wrapperClassName="h-full min-h-0 rounded-none border-0 bg-transparent"
                        />
                    </div>
                    <span className="pointer-events-none absolute inset-x-0 bottom-0 flex h-12 items-end justify-center bg-gradient-to-t from-background to-transparent pb-2.5 opacity-0 transition-opacity duration-150 group-hover:opacity-100">
                        <span className="rounded-full border border-border bg-card/90 px-2.5 py-1 text-[10.5px] font-semibold text-foreground shadow-sm backdrop-blur-sm">
                            Open full architecture view
                        </span>
                    </span>
                </div>

                <div className="flex min-w-0 flex-col justify-center gap-4 pt-0.5">
                    <DetailsList rows={allRows} />
                    <ResourceStrip service={service} />
                </div>
            </div>

            <BuildLogsSection deployments={deployments} />
        </section>
    );
}
