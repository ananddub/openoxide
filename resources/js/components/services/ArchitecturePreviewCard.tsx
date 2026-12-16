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
import { router } from '@inertiajs/react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { useDeploymentLogs } from '../../hooks/useDeploymentFallbackPolling';
import { cn } from '../../lib/utils';
import { formatBytes, formatCpu, memoryCap, statsFromService } from '../shared/serviceStats';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import { ArchitectureCanvas } from '../lazy';
import {
    type DeploymentItem,
    type ScheduleItem,
    type ServiceBackupItem,
    type ServiceDependency,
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
    wide?: boolean;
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
        <dl className="divide-y divide-border/50 overflow-hidden rounded-xl border border-border/70 bg-background/40">
            {rows.map((row) => {
                const RowIcon = row.icon ?? ROW_ICONS[row.label];
                return (
                    <div key={row.label} className="flex min-w-0 items-center gap-4 px-4 py-3">
                        <dt className="flex w-24 shrink-0 items-center gap-2 text-xs font-medium text-muted-foreground">
                            {RowIcon && <RowIcon className="size-3.5 shrink-0 opacity-70" />}
                            {row.label}
                        </dt>
                        <dd className="flex min-w-0 flex-1 items-center justify-end text-right text-sm font-medium text-foreground">
                            {row.value}
                        </dd>
                    </div>
                );
            })}
        </dl>
    );
}

function StatTile({ label, value, sub, title }: { label: string; value: string; sub: string; title?: string }) {
    return (
        <div
            className="flex min-w-0 flex-col gap-1 rounded-xl border border-border/70 bg-background/40 px-4 py-3 transition-colors hover:bg-muted/30"
            title={title}
        >
            <span className="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">{label}</span>
            <span className="truncate mt-0.5 font-mono text-xl leading-tight font-semibold tracking-tight text-foreground tabular-nums">
                {value}
            </span>
            <span className="truncate text-[11px] text-muted-foreground">{sub}</span>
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
    const memSub = service.memory_limit
        ? `limit ${service.memory_limit}${unapplied ? ' · redeploy to apply' : ''}`
        : 'no limit';

    return (
        <div className="flex flex-col gap-2.5">
            <div className="flex items-center gap-2 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
                <Gauge className="size-3.5" />
                Resource usage
                <span
                    className={cn(
                        'ml-auto size-1.5 rounded-full',
                        isRunning ? 'bg-emerald-500' : 'bg-muted-foreground/40',
                    )}
                />
            </div>
            <div className="grid grid-cols-2 gap-3">
                <StatTile
                    label="CPU"
                    value={stats ? formatCpu(stats.cpu_percent) : '—'}
                    sub={service.cpu_limit ? `limit ${service.cpu_limit} vCPU` : 'no limit'}
                />
                <StatTile
                    label="Memory"
                    value={stats ? formatBytes(stats.mem_used) : '—'}
                    sub={memSub}
                    title={memSub}
                />
                <StatTile label="Replicas" value={`${service.replicas || 1}x`} sub={isRunning ? 'running' : 'idle'} />
                <StatTile label="Network" value={String(service.port || 3000)} sub={isRunning ? 'live' : 'idle'} />
            </div>
            {isRunning && !stats && (
                <p className="text-[11px] text-muted-foreground">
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
    const logs = useDeploymentLogs({ id: latest?.id ?? 0, logs: latest?.logs }, active, () =>
        router.reload({ only: ['deployments', 'service'] }),
    );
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
                    logs={logs}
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
    dependencies: ServiceDependency[];
    deployments: DeploymentItem[];
    actions: ReactNode;
    onOpenArchitecture: () => void;
}

export function ArchitecturePreviewCard({
    service,
    domains,
    schedules,
    backups,
    dependencies,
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

    const sourceText =
        service.repo_url ||
        service.image ||
        (service.kind === 'compose' ? 'docker-compose.yml' : service.build_type || 'No repository');

    const extraRows: PreviewRow[] =
        service.kind === 'database'
            ? [
                  {
                      label: 'Engine',
                      value: (
                          <span className="min-w-0 truncate font-mono text-[13px] capitalize">
                              {service.db_kind || 'postgres'}
                          </span>
                      ),
                  },
                  {
                      label: 'Port',
                      value: (
                          <span className="min-w-0 truncate font-mono text-[13px]">
                              {service.external_port || dbInternalPort(service.db_kind)}
                          </span>
                      ),
                  },
              ]
            : [
                  {
                      label: 'Source',
                      wide: true,
                      value: (
                          <span className="min-w-0 truncate font-mono text-[13px]" title={sourceText}>
                              {sourceText}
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
                <h2 className="flex items-center gap-2.5 text-sm font-semibold text-foreground">
                    <span className="flex size-7 items-center justify-center rounded-lg bg-primary/10 text-primary">
                        <Network className="size-4" />
                    </span>
                    Production Architecture
                </h2>
                {actions}
            </div>

            <div className="grid gap-5 p-4 sm:p-5 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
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
                    className="group relative flex min-h-[300px] cursor-pointer overflow-hidden rounded-xl border border-border/70 bg-muted/30 transition-[box-shadow] outline-none hover:shadow-md focus-visible:ring-2 focus-visible:ring-ring lg:min-h-[420px]"
                >
                    <div className="pointer-events-none h-full w-full">
                        <ArchitectureCanvas
                            readOnly
                            service={service}
                            domains={domains}
                            schedules={schedules}
                            backups={backups}
                            dependencies={dependencies}
                            wrapperClassName="h-full min-h-0 rounded-none border-0 bg-transparent"
                        />
                    </div>
                    <span className="pointer-events-none absolute inset-x-0 bottom-0 flex h-12 items-end justify-center bg-gradient-to-t from-background to-transparent pb-2.5 opacity-0 transition-opacity duration-150 group-hover:opacity-100">
                        <span className="rounded-full border border-border bg-card/90 px-2.5 py-1 text-[10.5px] font-semibold text-foreground shadow-sm backdrop-blur-sm">
                            Open full architecture view
                        </span>
                    </span>
                </div>

                <div className="flex min-w-0 flex-col gap-5">
                    <DetailsList rows={allRows} />
                    <ResourceStrip service={service} />
                </div>
            </div>

            <BuildLogsSection deployments={deployments} />
        </section>
    );
}
