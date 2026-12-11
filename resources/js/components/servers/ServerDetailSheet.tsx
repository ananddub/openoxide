import { Trash2 } from 'lucide-react';
import { type ReactNode } from 'react';
import { OsLogo } from '../OsLogo';
import { ScriptSchedules, type ScriptSchedule } from '../shared/ScriptSchedules';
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

function Gauge({ label, kind, percent }: { label: string; kind: 'cpu' | 'mem'; percent: number | null }) {
    const value = percent === null ? 'No stats' : `${percent.toFixed(1)}%`;

    return (
        <div className="flex items-center gap-3 px-4 py-3">
            <UsageRing kind={kind} percent={percent ?? 0} ready={percent !== null} title={`${label} ${value}`} />
            <div>
                <p className="text-xs text-muted-foreground">{label}</p>
                <p className="font-mono text-sm text-foreground tabular-nums">{value}</p>
            </div>
        </div>
    );
}

export function ServerDetailSheet({
    server,
    schedules,
    open,
    onClose,
    onDelete,
}: {
    server: ServerDetail | undefined;
    schedules: ScriptSchedule[];
    open: boolean;
    onClose: () => void;
    onDelete: () => void;
}) {
    return (
        <Sheet open={open && server !== undefined} onOpenChange={(next) => !next && onClose()}>
            {server && (
                <SheetContent side="right" className="sm:data-[side=right]:max-w-[480px]">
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
                                <Gauge label="CPU" kind="cpu" percent={server.cpu_percent} />
                                <Gauge label="Memory" kind="mem" percent={server.memory_percent} />
                            </div>
                        </Section>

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

                        {!server.is_local && (
                            <Section title="Schedules">
                                <ScriptSchedules
                                    schedules={schedules}
                                    createUrl={`/servers/${server.id}/schedules`}
                                    description="Cron scripts that run on this server."
                                />
                            </Section>
                        )}
                    </div>

                    {!server.is_local && (
                        <SheetFooter className="justify-between">
                            <Button type="button" variant="outline" className="text-danger" onClick={onDelete}>
                                <Trash2 className="size-3.5" />
                                Delete
                            </Button>
                        </SheetFooter>
                    )}
                </SheetContent>
            )}
        </Sheet>
    );
}
