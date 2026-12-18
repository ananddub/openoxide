import { router, useHttp } from '@inertiajs/react';
import { useEcho } from '@laravel/echo-react';
import { LogViewer } from '../services/LogViewer';
import {
    Activity,
    Bot,
    Boxes,
    Check,
    Copy,
    GitPullRequestArrow,
    Loader2,
    type LucideIcon,
    Play,
    RefreshCw,
    RotateCw,
    ScrollText,
    Square,
    Trash2,
} from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useLiveServerMetrics } from '../../hooks/useLiveServerMetrics';
import { useRetained } from '../../hooks/useRetained';
import { errorMessage } from '../../lib/errorMessage';
import { echoEnabled } from '../../lib/reverb';
import { useEventSource } from '../../hooks/useEventSource';
import { copyText } from '../../lib/clipboard';
import { toast } from '../../lib/toast';
import type { AgentCommandRun, AgentMetrics, AgentOverview, AgentStatus, CommandKind } from '../../types/agent';
import { formatBytes, formatMemoryPair } from '../shared/serviceStats';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { SearchSelect } from '../ui/search-select';
import { iconOption } from '../shared/OptionIcons';

const STATUS_STYLE: Record<AgentStatus, string> = {
    connected: 'border-success-border bg-success-bg text-success',
    updating: 'border-info-border bg-info-bg text-info',
    unreachable: 'border-danger-border bg-danger-bg text-danger',
    disconnected: 'border-neutral-border bg-neutral-bg text-neutral',
};

const COMMANDS: Array<{
    kind: CommandKind;
    label: string;
    field?: 'name' | 'dir';
    icon: LucideIcon;
}> = [
    { kind: 'ping', label: 'Ping', icon: Activity },
    { kind: 'docker_ps', label: 'docker ps', icon: Boxes },
    {
        kind: 'docker_logs',
        label: 'docker logs',
        field: 'name',
        icon: ScrollText,
    },
    {
        kind: 'docker_restart',
        label: 'docker restart',
        field: 'name',
        icon: RotateCw,
    },
    { kind: 'docker_stop', label: 'docker stop', field: 'name', icon: Square },
    {
        kind: 'git_pull',
        label: 'git pull',
        field: 'dir',
        icon: GitPullRequestArrow,
    },
];

export function AgentStatusBadge({ status }: { status: AgentStatus | undefined }) {
    const value = status ?? 'disconnected';

    return (
        <span
            className={`inline-flex shrink-0 items-center rounded-full border px-2 py-0.5 font-mono text-[10px] uppercase ${STATUS_STYLE[value]}`}
        >
            agent {value}
        </span>
    );
}

function Meter({ label, percent, detail }: { label: string; percent: number; detail: string }) {
    const clamped = Math.max(0, Math.min(100, percent));

    return (
        <div>
            <div className="flex items-baseline justify-between gap-2 text-xs">
                <span className="text-muted-foreground">{label}</span>
                <span className="font-mono text-foreground tabular-nums">{detail}</span>
            </div>
            <div className="mt-1.5 h-1.5 overflow-hidden rounded-full bg-secondary">
                <div
                    className="h-full rounded-full bg-foreground/80 transition-[width] duration-300"
                    style={{ width: `${clamped}%` }}
                />
            </div>
        </div>
    );
}

function Metrics({ metrics }: { metrics: AgentMetrics }) {
    const memPercent = metrics.mem_total ? (metrics.mem_used / metrics.mem_total) * 100 : 0;
    const diskPercent = metrics.disk_total ? (metrics.disk_used / metrics.disk_total) * 100 : 0;

    return (
        <div className="space-y-3">
            <Meter label="CPU" percent={metrics.cpu_percent} detail={`${metrics.cpu_percent.toFixed(1)}%`} />
            <Meter label="Memory" percent={memPercent} detail={formatMemoryPair(metrics.mem_used, metrics.mem_total)} />
            <Meter
                label="Disk"
                percent={diskPercent}
                detail={`${formatBytes(metrics.disk_used)} / ${formatBytes(metrics.disk_total)}`}
            />
        </div>
    );
}

/** Subscribes to the private server channel; mounted only when Echo is configured. */
function LiveChannel({ serverId, onStatus }: { serverId: number; onStatus: () => void }) {
    useEcho(`servers.${serverId}`, '.agent.status', onStatus);

    return null;
}

function CommandRunner({ serverId, disabled }: { serverId: number; disabled: boolean }) {
    const http = useHttp<{ kind: CommandKind; name: string; dir: string; tail: number }, AgentCommandRun>({
        kind: 'docker_ps',
        name: '',
        dir: '',
        tail: 100,
    });
    const [output, setOutput] = useState('');
    const [running, setRunning] = useState(false);
    const [copied, setCopied] = useState(false);
    const { open, close } = useEventSource();
    const endRef = useRef<HTMLDivElement | null>(null);
    const selected = COMMANDS.find((c) => c.kind === http.data.kind) ?? COMMANDS[0];

    useEffect(() => {
        endRef.current?.scrollIntoView({ block: 'end' });
    }, [output]);

    const follow = useCallback(
        (commandId: number) => {
            open(`/agent-commands/${commandId}/output`, {
                events: {
                    output: (event) => {
                        const { text } = JSON.parse(event.data) as { text: string };
                        setOutput((current) => current + text);
                    },
                    done: (event) => {
                        const { status, exit_code } = JSON.parse(event.data) as {
                            status: string;
                            exit_code: number | null;
                        };
                        const exit = exit_code === null ? '' : `, exit ${exit_code}`;
                        setOutput((current) => `${current}\n[${status}${exit}]\n`);
                        setRunning(false);
                        close();
                    },
                },
                onError: () => setRunning(false),
            });
        },
        [open, close],
    );

    const run = () => {
        setOutput('');
        setRunning(true);
        http.post(`/servers/${serverId}/agent-commands`, {
            onSuccess: (response: unknown) => follow((response as AgentCommandRun).id),
            onError: (errors) => {
                setRunning(false);
                toast.error((errors as { error?: string }).error ?? 'Command was rejected.');
            },
            onHttpException: (response) => {
                toast.error(errorMessage(response.data) ?? 'Command was rejected.');
            },
        }).catch(() => setRunning(false));
    };

    const copyOutput = async () => {
        if (!output || !(await copyText(output))) return;
        setCopied(true);
        setTimeout(() => setCopied(false), 1500);
    };

    return (
        <div className="overflow-hidden rounded-lg border border-border bg-card">
            <div className="flex items-center justify-between gap-2 border-b border-border bg-muted/40 px-4 py-2.5">
                <span className="text-xs font-medium text-foreground">Commands &amp; Logs</span>
                <div className="flex items-center gap-2">
                    {running && (
                        <span className="inline-flex items-center gap-1 font-mono text-[11px] text-muted-foreground">
                            <Loader2 className="size-3 animate-spin" />
                            Running
                        </span>
                    )}
                    {output && (
                        <>
                            <button
                                type="button"
                                onClick={copyOutput}
                                className="inline-flex items-center gap-1 text-xs text-muted-foreground transition-colors hover:text-foreground"
                            >
                                {copied ? (
                                    <>
                                        <Check className="size-3 text-success" />
                                        Copied
                                    </>
                                ) : (
                                    <>
                                        <Copy className="size-3" />
                                        Copy
                                    </>
                                )}
                            </button>
                            <button
                                type="button"
                                onClick={() => setOutput('')}
                                disabled={running}
                                className="inline-flex items-center gap-1 text-xs text-muted-foreground transition-colors hover:text-foreground disabled:opacity-40"
                                title="Clear output"
                            >
                                <Trash2 className="size-3" />
                                Clear
                            </button>
                        </>
                    )}
                </div>
            </div>

            <div className="flex flex-wrap items-center gap-2 border-b border-border p-3">
                <SearchSelect
                    aria-label="Command"
                    className="h-8 w-auto min-w-[140px]"
                    searchPlaceholder="Search commands…"
                    value={http.data.kind}
                    onValueChange={(value) => http.setData('kind', value as CommandKind)}
                    options={COMMANDS.map((command) => iconOption(command.kind, command.label, command.icon))}
                />
                {selected.field && (
                    <input
                        value={http.data[selected.field]}
                        onChange={(e) => http.setData(selected.field as 'name' | 'dir', e.target.value)}
                        placeholder={selected.field === 'dir' ? '/opt/openoxide/apps/1' : 'container name'}
                        className="h-8 min-w-[140px] flex-1 rounded-md border border-input bg-card px-2.5 font-mono text-xs text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                    />
                )}
                <Button type="button" size="sm" onClick={run} disabled={disabled || running} className="ml-auto">
                    {running ? <Loader2 className="size-3.5 animate-spin" /> : <Play className="size-3.5" />}
                    Run
                </Button>
            </div>

            <LogViewer
                logs={output}
                emptyText={
                    disabled ? 'The agent is not connected.' : 'Select a command and click Run to stream output.'
                }
                live={running}
                bodyClassName="max-h-64 min-h-28"
            />
        </div>
    );
}

export function AgentPanel({ server, onClose }: { server: { id: number; name: string } | null; onClose: () => void }) {
    const overviewHttp = useHttp<Record<string, never>, AgentOverview>({});
    const [overview, setOverview] = useState<AgentOverview | null>(null);
    const [fetchedMetrics, setMetrics] = useState<AgentMetrics | null>(null);
    const [loading, setLoading] = useState(false);
    const serverId = server?.id;
    const { metricsFor, feeds } = useLiveServerMetrics([serverId]);
    const metrics = metricsFor(serverId) ?? fetchedMetrics;
    const shown = useRetained(server);
    const shownServerId = useRef(serverId);
    shownServerId.current = serverId;

    const load = useCallback(() => {
        if (serverId === undefined) return;
        setLoading(true);
        overviewHttp
            .get(`/servers/${serverId}/agent`, {
                onSuccess: (response: unknown) => {
                    // A late answer for the previously opened server must not fill this panel.
                    if (shownServerId.current !== serverId) return;
                    const next = response as AgentOverview;
                    setOverview(next);
                    setMetrics(next.metrics);
                },
                onFinish: () => setLoading(false),
            })
            .catch(() => setLoading(false));
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [serverId]);

    useEffect(() => {
        setOverview(null);
        setMetrics(null);
    }, [shown?.id]);

    useEffect(() => {
        load();
        if (serverId === undefined || echoEnabled) return;
        const timer = window.setInterval(load, 10_000);
        return () => window.clearInterval(timer);
    }, [serverId, load]);

    const outdated = Boolean(overview?.latest_version && overview.version !== overview.latest_version);

    return (
        <Sheet open={server !== null} onOpenChange={(open) => !open && onClose()}>
            <SheetContent side="right" className="w-full sm:data-[side=right]:max-w-[560px]">
                <SheetHeader>
                    <SheetTitle className="flex items-center gap-2 pr-8">
                        <Bot className="size-4 shrink-0 text-muted-foreground" />
                        <span className="truncate">{shown?.name ? `${shown.name} agent` : 'Server agent'}</span>
                    </SheetTitle>
                    <SheetDescription>Host service status, live metrics, and typed commands.</SheetDescription>
                </SheetHeader>

                {feeds}
                {server && echoEnabled && <LiveChannel serverId={server.id} onStatus={load} />}

                <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-6 py-5">
                    <div className="overflow-hidden rounded-lg border border-border bg-card">
                        <div className="flex items-center justify-between gap-2 border-b border-border bg-muted/40 px-4 py-2.5">
                            <span className="text-xs font-medium text-foreground">Agent Status</span>
                            <div className="flex items-center gap-1.5">
                                {overview === null && loading ? (
                                    <span className="inline-flex items-center gap-1.5 font-mono text-[11px] text-muted-foreground">
                                        <Loader2 className="size-3 animate-spin" />
                                        Checking…
                                    </span>
                                ) : (
                                    <AgentStatusBadge status={overview?.status} />
                                )}
                                <Button
                                    type="button"
                                    size="icon-xs"
                                    variant="ghost"
                                    onClick={load}
                                    disabled={loading}
                                    title="Refresh agent status"
                                >
                                    <RefreshCw className={`size-3 ${loading ? 'animate-spin' : ''}`} />
                                    <span className="sr-only">Refresh</span>
                                </Button>
                            </div>
                        </div>

                        <div className="space-y-2.5 px-4 py-3 text-xs">
                            <div className="flex flex-wrap items-center justify-between gap-2">
                                <span className="text-muted-foreground">Version</span>
                                <span className="font-mono text-foreground">
                                    {overview?.version
                                        ? `v${overview.version}${overview.arch ? ` · ${overview.arch}` : ''}`
                                        : overview === null && loading
                                          ? 'Loading…'
                                          : 'Not installed'}
                                </span>
                            </div>

                            {overview?.last_heartbeat_at && (
                                <div className="flex flex-wrap items-center justify-between gap-2">
                                    <span className="text-muted-foreground">Last heartbeat</span>
                                    <span className="font-mono text-foreground tabular-nums">
                                        {new Date(overview.last_heartbeat_at).toLocaleTimeString()}
                                    </span>
                                </div>
                            )}

                            {overview?.error && overview.status !== 'connected' && (
                                <div
                                    role="alert"
                                    className="rounded-md border border-danger-border bg-danger-bg px-3 py-2 font-mono text-[11px] break-words text-danger"
                                >
                                    {overview.error}
                                </div>
                            )}

                            {outdated && (
                                <div className="flex items-center justify-between gap-2 border-t border-border pt-2.5">
                                    <span className="text-muted-foreground">
                                        Update available:{' '}
                                        <span className="font-mono text-foreground">v{overview?.latest_version}</span>
                                    </span>
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        onClick={() =>
                                            router.post(
                                                `/servers/${server?.id}/agent/upgrades`,
                                                {},
                                                { preserveScroll: true },
                                            )
                                        }
                                    >
                                        <RefreshCw className="size-3.5" />
                                        Update
                                    </Button>
                                </div>
                            )}
                        </div>
                    </div>

                    <div className="overflow-hidden rounded-lg border border-border bg-card">
                        <div className="flex items-center justify-between gap-2 border-b border-border bg-muted/40 px-4 py-2.5">
                            <span className="text-xs font-medium text-foreground">Live Metrics</span>
                            {metrics && (
                                <span className="font-mono text-[11px] text-muted-foreground tabular-nums">
                                    Load {metrics.load1.toFixed(2)} · {metrics.containers_running}{' '}
                                    {metrics.containers_running === 1 ? 'container' : 'containers'}
                                </span>
                            )}
                        </div>
                        <div className="p-4">
                            {metrics ? (
                                <Metrics metrics={metrics} />
                            ) : (
                                <p className="text-xs text-muted-foreground">
                                    {overview === null && loading ? 'Loading metrics…' : 'No metrics received yet.'}
                                </p>
                            )}
                        </div>
                    </div>

                    {shown && <CommandRunner serverId={shown.id} disabled={!overview?.live} />}
                </div>
            </SheetContent>
        </Sheet>
    );
}
