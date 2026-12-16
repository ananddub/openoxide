import { router } from '@inertiajs/react';
import {
    Activity,
    ArrowDownUp,
    ChartColumn,
    Loader2,
    RefreshCw,
    ShieldCheck,
    Timer,
    Users,
    type LucideIcon,
} from 'lucide-react';
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { csrfToken } from '../../lib/csrfToken';
import { cn } from '../../lib/utils';
import { SectionHeader, SlidingGroup, ToolbarButton } from '../ListKit';
import { formatBytes } from '../shared/serviceStats';
import { Button } from '../ui/button';
import { AnalyticsGeography } from './AnalyticsGeography';
import { AnalyticsRequestsChart, Sparkline } from './AnalyticsRequestsChart';
import {
    RANGES,
    share,
    STATUS_CLASSES,
    type Point,
    type Range,
    type Ranked,
    type StatusCounts,
} from './analyticsFormat';
import { sampleReport } from './analyticsSampleData';
import type { ServiceDetail } from './types';

interface Report {
    range: Range;
    step_seconds: number;
    live_visitors: number;
    summary: StatusCounts & {
        requests: number;
        bytes_sent: number;
        error_rate: number;
        avg_latency_ms: number;
    };
    series: Point[];
    countries: Ranked[];
    regions: Ranked[];
    paths: Ranked[];
}

function Kpi({
    icon: Icon,
    label,
    value,
    badge,
    spark,
    children,
}: {
    icon: LucideIcon;
    label: string;
    value: string;
    badge?: ReactNode;
    spark?: ReactNode;
    children: ReactNode;
}) {
    return (
        <div className="flex h-full min-w-0 flex-col rounded-xl border border-border bg-card p-4">
            <div className="flex items-center justify-between gap-2 text-xs text-muted-foreground">
                {label}
                <Icon className="size-3.5 shrink-0" />
            </div>
            <div className="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1">
                <span className="text-2xl font-semibold tracking-[-0.02em] text-foreground tabular-nums">{value}</span>
                {badge}
            </div>
            {spark && <div className="mt-3">{spark}</div>}
            <div className="mt-auto pt-3 text-[11px] text-muted-foreground tabular-nums">{children}</div>
        </div>
    );
}

function Pill({ tone, children }: { tone: 'success' | 'warning' | 'danger'; children: ReactNode }) {
    const tones = {
        success: 'border-success-border bg-success-bg text-success',
        warning: 'border-warning-border bg-warning-bg text-warning',
        danger: 'border-danger-border bg-danger-bg text-danger',
    };
    return (
        <span className={cn('rounded-full border px-2 py-0.5 text-[11px] font-medium', tones[tone])}>{children}</span>
    );
}

function StatusBar({ counts, total, className }: { counts: StatusCounts; total: number; className?: string }) {
    return (
        <div className={cn('flex gap-0.5 overflow-hidden rounded-full bg-muted', className)}>
            {STATUS_CLASSES.filter((status) => counts[status.key] > 0).map((status) => (
                <div
                    key={status.key}
                    className={cn('min-w-1', status.color)}
                    style={{ flexGrow: counts[status.key] / Math.max(1, total), flexBasis: 0 }}
                    title={`${status.label}: ${counts[status.key].toLocaleString()}`}
                />
            ))}
        </div>
    );
}

function Summary({ report }: { report: Report }) {
    const { summary } = report;
    const errors = summary.status_4xx + summary.status_5xx;
    const latency = summary.avg_latency_ms;
    const seconds = Math.max(1, report.series.length * report.step_seconds);
    const peak = Math.max(0, ...report.series.map((point) => point.requests));

    return (
        <div className="grid grid-cols-2 gap-3 @3xl:grid-cols-4">
            <Kpi
                icon={Activity}
                label="Total requests"
                value={summary.requests.toLocaleString()}
                spark={
                    <Sparkline
                        values={report.series.map((point) => point.requests)}
                        className="text-blue-500 dark:text-blue-400"
                    />
                }
            >
                {(summary.requests / (seconds / 60)).toFixed(1)} / min average · peak {peak.toLocaleString()}
            </Kpi>
            <Kpi
                icon={ShieldCheck}
                label="Error rate"
                value={`${(summary.error_rate * 100).toFixed(1)}%`}
                spark={
                    <Sparkline
                        values={report.series.map((point) => point.status_4xx + point.status_5xx)}
                        className="text-red-500"
                    />
                }
                badge={
                    <Pill
                        tone={summary.error_rate < 0.01 ? 'success' : summary.error_rate < 0.05 ? 'warning' : 'danger'}
                    >
                        {summary.error_rate < 0.01 ? 'Healthy' : summary.error_rate < 0.05 ? 'Elevated' : 'High'}
                    </Pill>
                }
            >
                {share(summary.status_2xx, summary.requests)} 2xx · {errors.toLocaleString()} errors
            </Kpi>
            <Kpi
                icon={Timer}
                label="Avg latency"
                value={summary.requests === 0 ? '—' : `${Math.round(latency).toLocaleString()} ms`}
                badge={
                    summary.requests > 0 && (
                        <Pill tone={latency < 300 ? 'success' : latency < 1000 ? 'warning' : 'danger'}>
                            {latency < 300 ? 'Fast' : latency < 1000 ? 'Moderate' : 'Slow'}
                        </Pill>
                    )
                }
            >
                Mean response time at the proxy
            </Kpi>
            <Kpi icon={ArrowDownUp} label="Bandwidth" value={formatBytes(summary.bytes_sent)}>
                {formatBytes(Math.round(summary.bytes_sent / Math.max(1, summary.requests)))} per response
            </Kpi>
        </div>
    );
}

function StatusCodes({ summary }: { summary: Report['summary'] }) {
    return (
        <section className="flex h-full flex-col rounded-xl border border-border bg-card p-4">
            <h4 className="text-sm font-medium text-foreground">Status codes</h4>
            <StatusBar counts={summary} total={summary.requests} className="mt-4 h-2.5" />
            <ul className="mt-3 divide-y divide-border text-xs">
                {STATUS_CLASSES.map((status) => (
                    <li key={status.key} className="flex items-center gap-2 py-2">
                        <span className={cn('size-2 rounded-[2px]', status.color)} />
                        <span className="font-mono text-foreground">{status.label}</span>
                        <span className="flex-1 truncate text-muted-foreground">{status.name}</span>
                        <span className="font-medium text-foreground tabular-nums">
                            {summary[status.key].toLocaleString()}
                        </span>
                        <span className="w-12 text-right text-muted-foreground tabular-nums">
                            {share(summary[status.key], summary.requests)}
                        </span>
                    </li>
                ))}
            </ul>
        </section>
    );
}

function TopPaths({ paths, total }: { paths: Ranked[]; total: number }) {
    const peak = Math.max(1, ...paths.map((row) => row.requests));

    return (
        <section className="flex h-full min-w-0 flex-col rounded-xl border border-border bg-card p-4">
            <h4 className="text-sm font-medium text-foreground">Top paths</h4>
            <table className="mt-2 w-full table-fixed text-xs">
                <thead className="text-[11px] text-muted-foreground">
                    <tr className="border-b border-border">
                        <th className="py-1.5 pl-2 text-left font-medium">Path</th>
                        <th className="hidden w-20 text-right font-medium @xl:table-cell">Sent</th>
                        <th className="w-20 text-right font-medium">Requests</th>
                        <th className="w-14 pr-2 text-right font-medium">Share</th>
                    </tr>
                </thead>
                {paths.length > 0 && (
                    <tbody className="tabular-nums">
                        {paths.map((row) => (
                            <tr key={row.value} className="hover:bg-muted">
                                <td className="py-1 pr-3">
                                    <div className="relative px-2 py-1">
                                        <span
                                            className="absolute inset-y-0 left-0 rounded bg-blue-500/10 dark:bg-blue-400/15"
                                            style={{ width: `${(row.requests / peak) * 100}%` }}
                                        />
                                        <span
                                            className="relative block truncate font-mono text-foreground"
                                            title={row.value}
                                        >
                                            {row.value}
                                        </span>
                                    </div>
                                </td>
                                <td className="hidden text-right text-muted-foreground @xl:table-cell">
                                    {formatBytes(row.bytes_sent)}
                                </td>
                                <td className="text-right font-medium text-foreground">
                                    {row.requests.toLocaleString()}
                                </td>
                                <td className="pr-2 text-right text-muted-foreground">{share(row.requests, total)}</td>
                            </tr>
                        ))}
                    </tbody>
                )}
            </table>
            {paths.length === 0 && (
                <div className="flex flex-1 items-center justify-center py-6 text-center text-xs text-muted-foreground">
                    No paths recorded yet
                </div>
            )}
        </section>
    );
}

function NoTraffic() {
    return (
        <div className="flex items-start gap-3 rounded-xl border border-dashed border-border px-4 py-3">
            <ChartColumn className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
            <div>
                <p className="text-sm font-medium text-foreground">No traffic recorded in this range</p>
                <p className="mt-0.5 text-xs text-muted-foreground">
                    Requests appear once this service has a domain and its server's proxy writes the JSON access log. On
                    a server set up earlier, apply the proxy configuration again, then press Refresh.
                </p>
            </div>
        </div>
    );
}

function Switch({ checked }: { checked: boolean }) {
    return (
        <span
            className={cn(
                'flex h-4 w-7 shrink-0 rounded-full p-0.5 transition-colors',
                checked ? 'bg-primary' : 'bg-muted-foreground/40',
            )}
        >
            <span
                className={cn(
                    'size-3 rounded-full transition-transform',
                    checked ? 'translate-x-3 bg-primary-foreground' : 'bg-background',
                )}
            />
        </span>
    );
}

function LiveVisitors({ count }: { count: number }) {
    return (
        <div
            title="Unique visitors in the last 5 minutes"
            className="inline-flex items-center gap-2 rounded-lg border border-border/60 bg-muted/40 px-3 py-1.5 text-xs whitespace-nowrap"
        >
            <div className="flex items-center gap-1.5">
                <span className="size-1.5 rounded-full bg-emerald-500 shadow-emerald-500/50 transition-colors duration-300" />
                <span className="font-medium text-foreground">Live</span>
            </div>
            <div className="flex items-center gap-1 border-l border-border/60 pl-2 text-muted-foreground">
                <Users className="size-3 text-muted-foreground/70" />
                <span className="font-mono font-medium text-foreground tabular-nums">{count.toLocaleString()}</span>
            </div>
        </div>
    );
}

// Temporary preview toggle, floating so it stays out of the header and sidebar.
function SampleDataToggle({ checked, onChange }: { checked: boolean; onChange: (checked: boolean) => void }) {
    return (
        <button
            type="button"
            role="switch"
            aria-checked={checked}
            onClick={() => onChange(!checked)}
            className="fixed right-4 bottom-4 z-40 flex cursor-pointer items-center gap-2 rounded-full border border-border bg-popover py-1.5 pr-2 pl-3 text-xs font-medium text-popover-foreground shadow-lg"
        >
            Sample data
            <Switch checked={checked} />
        </button>
    );
}

export function AnalyticsTab({ service }: { service: ServiceDetail }) {
    const [saving, setSaving] = useState(false);

    const setEnabled = (enabled: boolean) => {
        router.patch(
            `/services/${service.id}/analytics`,
            { enabled },
            {
                preserveState: true,
                preserveScroll: true,
                onStart: () => setSaving(true),
                onFinish: () => setSaving(false),
            },
        );
    };

    if (service.analytics_enabled) {
        return <AnalyticsDashboard service={service} saving={saving} onDisable={() => setEnabled(false)} />;
    }

    return (
        <div className="flex w-full flex-col gap-5">
            <SectionHeader title="Analytics" description="HTTP traffic recorded by the proxy." />
            <div className="flex flex-col items-center gap-3 rounded-xl border border-dashed border-border px-4 py-16 text-center">
                <ChartColumn className="size-6 text-muted-foreground" />
                <p className="text-sm font-medium text-foreground">Analytics is off for this service</p>
                <p className="max-w-md text-xs text-muted-foreground">
                    Enabling it records HTTP requests, status codes, latency, bandwidth, paths and regions from the
                    proxy. Only traffic received after you enable it is counted.
                </p>
                <Button size="sm" disabled={saving} onClick={() => setEnabled(true)}>
                    {saving && <Loader2 className="size-3.5 animate-spin" />}
                    Enable Analytics
                </Button>
            </div>
        </div>
    );
}

function AnalyticsDashboard({
    service,
    saving,
    onDisable,
}: {
    service: ServiceDetail;
    saving: boolean;
    onDisable: () => void;
}) {
    const [range, setRange] = useState<Range>('24h');
    const [report, setReport] = useState<Report | null>(null);
    const [error, setError] = useState('');
    const [syncing, setSyncing] = useState(false);
    // A slow response for an earlier range must not overwrite a newer one.
    const latest = useRef(0);

    const load = useCallback(async () => {
        const request = ++latest.current;
        try {
            const res = await fetch(`/services/${service.id}/analytics?range=${range}`, {
                headers: { Accept: 'application/json' },
            });
            if (!res.ok) throw new Error();
            const data = (await res.json()) as Report & { enabled: boolean };
            if (!data.enabled) {
                // Disabled elsewhere since this page loaded.
                router.reload({ only: ['service'] });
            } else if (request === latest.current) {
                setReport(data);
                setError('');
            }
        } catch {
            if (request === latest.current) setError('Analytics could not be loaded.');
        }
    }, [service.id, range]);

    useEffect(() => {
        void load();
        const poll = () => {
            if (!document.hidden) void load();
        };
        const timer = setInterval(poll, 15_000);
        document.addEventListener('visibilitychange', poll);
        return () => {
            clearInterval(timer);
            document.removeEventListener('visibilitychange', poll);
        };
    }, [load]);

    const refresh = async () => {
        setSyncing(true);
        let failure = '';
        try {
            const res = await fetch(`/services/${service.id}/analytics/syncs`, {
                method: 'POST',
                headers: { Accept: 'application/json', 'X-XSRF-TOKEN': csrfToken() },
            });
            if (!res.ok) {
                const body = (await res.json().catch(() => null)) as {
                    message?: string;
                } | null;
                failure = body?.message ?? 'The access log could not be read.';
            }
        } catch {
            failure = 'The access log could not be read.';
        }
        await load();
        if (failure) setError(failure);
        setSyncing(false);
    };

    const [sampling, setSampling] = useState(false);
    const sample = useMemo(() => (sampling ? sampleReport(range) : null), [sampling, range]);

    const current = sample ?? (report?.range === range ? report : null);
    const summary = current?.summary;
    // The live count does not depend on the range, so it stays up while a new range loads.
    const live = (sample ?? report)?.live_visitors;

    return (
        <div className="flex w-full flex-col gap-5">
            <SectionHeader
                title="Analytics"
                description="HTTP traffic recorded by the proxy."
                action={
                    <>
                        <button
                            type="button"
                            role="switch"
                            aria-checked
                            disabled={saving}
                            onClick={onDisable}
                            className="flex h-8 cursor-pointer items-center gap-2 px-1 text-xs font-medium text-muted-foreground hover:text-foreground disabled:cursor-default disabled:opacity-50"
                        >
                            Enabled
                            <Switch checked />
                        </button>
                        {live !== undefined && <LiveVisitors count={live} />}
                        <SlidingGroup
                            activeKey={range}
                            className="flex h-8 items-center rounded-lg border border-border bg-card p-0.5"
                        >
                            {RANGES.map((option) => (
                                <button
                                    key={option}
                                    type="button"
                                    aria-pressed={range === option}
                                    data-active={range === option}
                                    onClick={() => setRange(option)}
                                    className={cn(
                                        'relative z-10 h-full cursor-pointer rounded-md px-2.5 text-xs font-medium transition-colors duration-200 outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
                                        range === option
                                            ? 'text-foreground'
                                            : 'text-muted-foreground hover:text-foreground',
                                    )}
                                >
                                    {option}
                                </button>
                            ))}
                        </SlidingGroup>
                        <ToolbarButton
                            icon={RefreshCw}
                            label={syncing ? 'Refreshing…' : 'Refresh'}
                            disabled={syncing}
                            onClick={() => void refresh()}
                        />
                    </>
                }
            />

            {error && !sampling && (
                <p role="alert" className="text-xs text-red-600 dark:text-red-400">
                    {error}
                </p>
            )}

            {!current || !summary ? (
                !error && (
                    <div className="flex items-center justify-center gap-2 py-16 text-xs text-muted-foreground">
                        <Loader2 className="size-3.5 animate-spin" />
                        Loading analytics…
                    </div>
                )
            ) : (
                <div className="@container flex min-w-0 flex-col gap-3">
                    <Summary report={current} />
                    {summary.requests === 0 && <NoTraffic />}
                    <AnalyticsRequestsChart series={current.series} range={range} empty={summary.requests === 0} />
                    <AnalyticsGeography
                        countries={current.countries}
                        regions={current.regions}
                        total={summary.requests}
                    />
                    <div className="grid gap-3 @3xl:grid-cols-[19rem_minmax(0,1fr)]">
                        <StatusCodes summary={summary} />
                        <div className="@container h-full min-w-0">
                            <TopPaths paths={current.paths} total={summary.requests} />
                        </div>
                    </div>
                </div>
            )}

            <SampleDataToggle checked={sampling} onChange={setSampling} />
        </div>
    );
}
