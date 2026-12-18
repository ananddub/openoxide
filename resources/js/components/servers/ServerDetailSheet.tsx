import { Trash2, Wrench } from 'lucide-react';
import { type ReactNode } from 'react';
import { useLiveServerMetrics, memoryPercent } from '../../hooks/useLiveServerMetrics';
import { OsLogo } from '../OsLogo';
import { type LiveContainer, useLiveContainers } from '../shared/liveContainers';
import { formatContainerMemory, formatCpu, formatMemoryPair } from '../shared/serviceStats';
import { UsageRing } from '../shared/UsageRing';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { AgentStatusBadge } from './AgentPanel';
import { dockerLabel, type ServerCardData, STATUS_STYLE } from './ServerCard';

export interface ServerDetail extends ServerCardData {
    id: number;
    transport?: 'auto' | 'agent' | 'ssh';
}

const TRANSPORT_LABEL = { auto: 'Auto', agent: 'Agent', ssh: 'SSH' };

function Section({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="overflow-hidden rounded-lg border border-border bg-card">
            <h3 className="border-b border-border bg-muted/40 px-4 py-2.5 text-xs font-medium text-foreground">
                {title}
            </h3>
            {children}
        </section>
    );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
    return (
        <div className="flex items-start justify-between gap-4 px-4 py-2.5 text-xs">
            <dt className="shrink-0 text-muted-foreground">{label}</dt>
            <dd className="min-w-0 text-right font-mono break-all text-foreground">{children}</dd>
        </div>
    );
}

function Gauge({
    label,
    kind,
    percent,
    detail,
}: {
    label: string;
    kind: 'cpu' | 'mem';
    percent: number | null;
    detail?: string;
}) {
    const value = percent === null ? 'No stats' : `${percent.toFixed(1)}%`;

    return (
        <div className="flex items-center gap-3 px-4 py-3">
            <UsageRing kind={kind} percent={percent ?? 0} ready={percent !== null} title={`${label} ${value}`} />
            <div>
                <p className="text-xs text-muted-foreground">{label}</p>
                <p className="font-mono text-sm text-foreground tabular-nums">{value}</p>
                {detail && <p className="font-mono text-[11px] text-muted-foreground tabular-nums">{detail}</p>}
            </div>
        </div>
    );
}

/** Heaviest first, like `docker stats` sorted by CPU, then memory. */
function byUsage(containers: LiveContainer[]): LiveContainer[] {
    return containers
        .filter((c) => c.state === 'running')
        .sort((a, b) => (b.cpu_percent ?? 0) - (a.cpu_percent ?? 0) || (b.mem_used ?? 0) - (a.mem_used ?? 0));
}

function ContainerUsage({ containers }: { containers: LiveContainer[] | null }) {
    const rows = containers ? byUsage(containers) : [];

    return (
        <Section title="Containers">
            {rows.length === 0 ? (
                <p className="px-4 py-3 text-xs text-muted-foreground">
                    {containers === null ? 'Waiting for usage…' : 'No running containers.'}
                </p>
            ) : (
                <table className="w-full text-xs">
                    <thead className="text-muted-foreground">
                        <tr className="border-b border-border">
                            <th className="px-4 py-2 text-left font-normal">Name</th>
                            <th className="px-2 py-2 text-right font-normal">CPU</th>
                            <th className="px-4 py-2 text-right font-normal">Memory</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y divide-border font-mono tabular-nums">
                        {rows.map((c) => (
                            <tr key={c.name}>
                                <td className="max-w-[180px] truncate px-4 py-2 text-foreground" title={c.name}>
                                    {c.name}
                                </td>
                                <td className="px-2 py-2 text-right">
                                    {c.cpu_percent === null ? '—' : formatCpu(c.cpu_percent)}
                                </td>
                                <td className="px-4 py-2 text-right">
                                    {c.mem_used === null ? '—' : formatContainerMemory(c.mem_used, c.mem_limit)}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </Section>
    );
}

export function ServerDetailSheet({
    server,
    open,
    onClose,
    onDelete,
    onSetup,
}: {
    server: ServerDetail | undefined;
    open: boolean;
    onClose: () => void;
    onDelete: () => void;
    onSetup: () => void;
}) {
    const serverId = open ? server?.id : undefined;
    const { metricsFor, feeds: metricFeeds } = useLiveServerMetrics([serverId]);
    const { serverContainers, feeds: containerFeeds } = useLiveContainers([serverId ?? null]);
    const live = metricsFor(serverId);
    const cpu = live ? live.cpu_percent : (server?.cpu_percent ?? null);
    const memory = live ? memoryPercent(live) : (server?.memory_percent ?? null);
    const used = live ? live.mem_used : server?.mem_used;
    const total = live ? live.mem_total : server?.mem_total;

    return (
        <Sheet open={open && server !== undefined} onOpenChange={(next) => !next && onClose()}>
            {server && (
                <SheetContent side="right" className="sm:data-[side=right]:max-w-[480px]">
                    {metricFeeds}
                    {containerFeeds}
                    <SheetHeader>
                        <SheetTitle className="flex items-center gap-2.5 pr-8">
                            <OsLogo osInfo={server.os_info} />
                            <span className="truncate">{server.name}</span>
                        </SheetTitle>
                        <SheetDescription className="truncate font-mono text-xs">
                            {server.is_local ? 'localhost' : `${server.username}@${server.host}:${server.port}`}
                        </SheetDescription>
                    </SheetHeader>

                    <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-6 py-5">
                        <Section title="Resources">
                            <div className="grid grid-cols-2 divide-x divide-border">
                                <Gauge label="CPU" kind="cpu" percent={cpu} />
                                <Gauge
                                    label="Memory"
                                    kind="mem"
                                    percent={memory}
                                    detail={used != null && total ? formatMemoryPair(used, total) : undefined}
                                />
                            </div>
                            {live && (
                                <p className="border-t border-border px-4 py-2 text-[11px] text-muted-foreground">
                                    Load {live.load1.toFixed(2)}
                                </p>
                            )}
                        </Section>

                        <ContainerUsage containers={serverContainers(serverId)} />

                        <Section title="Connection">
                            <dl className="divide-y divide-border">
                                <Row label="Status">
                                    <span
                                        className={`rounded-full border px-2 py-0.5 text-[10px] uppercase ${STATUS_STYLE[server.status]}`}
                                    >
                                        {server.status}
                                    </span>
                                </Row>
                                <Row label="Agent">
                                    {server.agent_version ? (
                                        <AgentStatusBadge status={server.agent_status} />
                                    ) : (
                                        'Not installed'
                                    )}
                                </Row>
                                {server.agent_version && <Row label="Agent version">{server.agent_version}</Row>}
                                <Row label="Transport">{TRANSPORT_LABEL[server.transport ?? 'auto']}</Row>
                                <Row label="Host">{server.host}</Row>
                                <Row label="User">{server.username}</Row>
                                <Row label="Port">{server.port}</Row>
                            </dl>
                        </Section>

                        <Section title="System">
                            <dl className="divide-y divide-border">
                                <Row label="OS">{server.os_info || 'Not detected yet'}</Row>
                                <Row label="Docker">{dockerLabel(server.docker_version) || 'Not detected yet'}</Row>
                            </dl>
                        </Section>
                    </div>

                    {!server.is_local && (
                        <SheetFooter className="justify-between">
                            <Button type="button" variant="outline" className="text-danger" onClick={onDelete}>
                                <Trash2 className="size-3.5" />
                                Delete
                            </Button>
                            <Button type="button" onClick={onSetup}>
                                <Wrench className="size-3.5" />
                                Setup Server
                            </Button>
                        </SheetFooter>
                    )}
                </SheetContent>
            )}
        </Sheet>
    );
}
