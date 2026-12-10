import { Ellipsis, Loader2 } from 'lucide-react';
import type { MouseEvent } from 'react';
import { cn } from '../../lib/utils';
import type { AgentStatus } from '../../types/agent';
import { OsLogo } from '../OsLogo';
import { UsageRing } from '../shared/UsageRing';

export interface ServerCardData {
    name: string;
    host: string;
    port: number;
    username: string;
    is_local: boolean | null;
    status: 'pending' | 'online' | 'offline';
    os_info?: string | null;
    docker_version?: string | null;
    agent_version?: string | null;
    agent_status?: AgentStatus;
    cpu_percent: number | null;
    memory_percent: number | null;
}

export const STATUS_STYLE: Record<ServerCardData['status'], string> = {
    online: 'border-success-border bg-success-bg text-success',
    offline: 'border-danger-border bg-danger-bg text-danger',
    pending: 'border-neutral-border bg-neutral-bg text-neutral',
};

const STATUS_DOT: Record<ServerCardData['status'], string> = {
    online: 'bg-emerald-500',
    offline: 'bg-rose-500',
    pending: 'bg-muted-foreground/40',
};

const STATUS_LABEL: Record<ServerCardData['status'], string> = {
    online: 'Online',
    offline: 'Offline',
    pending: 'Pending',
};

function Usage({ label, name, percent }: { label: string; name: string; percent: number | null }) {
    return (
        <span className="flex flex-col items-center gap-0.5">
            <UsageRing
                percent={percent ?? 0}
                ready={percent !== null}
                title={percent !== null ? `${name} ${percent.toFixed(1)}%` : `${name} — no stats`}
            />
            <span className="font-mono text-[8px] tracking-wider text-muted-foreground uppercase">{label}</span>
        </span>
    );
}

export const dockerLabel = (version: string | null | undefined) =>
    version?.replace(/^(?:Docker version )?([^,\s]+).*$/, 'Docker $1');

export function ServerCard({
    server,
    settingUp,
    onOpen,
    onContextMenu,
}: {
    server: ServerCardData;
    settingUp: boolean;
    onOpen: () => void;
    onContextMenu: (e: MouseEvent) => void;
}) {
    const address = `${server.username}@${server.host}:${server.port}`;
    const system =
        [server.os_info, dockerLabel(server.docker_version)].filter(Boolean).join(' · ') || 'System not detected yet';
    const transport = server.agent_version ? `agent ${server.agent_status ?? 'disconnected'}` : 'SSH';

    return (
        <div
            onClick={onOpen}
            onContextMenu={onContextMenu}
            className="group flex min-w-0 cursor-pointer flex-col gap-3 rounded-xl border bg-card p-4 transition-colors duration-200 hover:border-primary/30"
        >
            <div className="flex min-w-0 items-center gap-3">
                {/* OsLogo is boxed for the table and detail sheet; the card shows it bare, like ServiceIcon. */}
                <div className="shrink-0 *:size-9 *:border-0 *:bg-transparent [&_img]:size-7 [&_svg]:size-7">
                    <OsLogo osInfo={server.os_info} title={system} />
                </div>
                <div className="min-w-0 flex-1">
                    <h3
                        className="truncate text-xs leading-snug font-bold text-foreground transition-colors group-hover:text-primary"
                        title={server.name}
                    >
                        <button type="button" className="max-w-full cursor-pointer truncate align-bottom">
                            {server.name}
                        </button>
                    </h3>
                    <p
                        className="truncate font-mono text-[10px] tracking-wider text-muted-foreground"
                        title={server.is_local ? system : address}
                    >
                        {server.is_local ? 'This machine' : server.host}
                    </p>
                </div>
                <div className="flex shrink-0 items-start gap-2">
                    <Usage label="CPU" name="CPU" percent={server.cpu_percent} />
                    <Usage label="RAM" name="Memory" percent={server.memory_percent} />
                </div>
            </div>

            <div className="flex items-center justify-between gap-2 border-t border-border pt-2.5">
                <span className="flex min-w-0 items-center gap-1.5 text-[11px] text-muted-foreground">
                    {settingUp ? (
                        <Loader2 className="size-3 shrink-0 animate-spin" />
                    ) : (
                        <span className={cn('size-1.5 shrink-0 rounded-full', STATUS_DOT[server.status])} />
                    )}
                    <span className="truncate">
                        <span className="font-medium text-foreground">
                            {settingUp ? 'Setting up' : STATUS_LABEL[server.status]}
                        </span>{' '}
                        · {transport}
                    </span>
                </span>
                <button
                    type="button"
                    onClick={onContextMenu}
                    className="-my-1 -mr-1 flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40 focus-visible:outline-none"
                    aria-label={`Actions for ${server.name}`}
                    title="Actions"
                >
                    <Ellipsis className="size-3.5" />
                </button>
            </div>
        </div>
    );
}
