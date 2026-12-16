import { MoreVertical, Loader2 } from 'lucide-react';
import type { MouseEvent } from 'react';
import { cn } from '../../lib/utils';
import type { AgentStatus } from '../../types/agent';
import { CARD_SURFACE, CardBody, CardFooter, CardHeader } from '../ListKit';
import { OsLogo } from '../OsLogo';
import { formatMemoryPair } from '../shared/serviceStats';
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
    mem_used?: number | null;
    mem_total?: number | null;
    created_at?: string;
    updated_at?: string;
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

function Usage({
    name,
    kind,
    percent,
    detail,
}: {
    name: string;
    kind: 'cpu' | 'mem';
    percent: number | null;
    detail?: string;
}) {
    return (
        <UsageRing
            kind={kind}
            percent={percent ?? 0}
            ready={percent !== null}
            title={
                percent !== null
                    ? `${name} ${percent.toFixed(1)}%${detail ? ` · ${detail}` : ''}`
                    : `${name} — no stats`
            }
        />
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
        <div onClick={onOpen} onContextMenu={onContextMenu} className={cn(CARD_SURFACE, 'cursor-pointer')}>
            <CardHeader
                icon={
                    /* OsLogo is boxed for the table and detail sheet; the card shows it bare, like ServiceIcon. */
                    <div className="shrink-0 *:size-9 *:border-0 *:bg-transparent [&_img]:size-7 [&_svg]:size-7">
                        <OsLogo osInfo={server.os_info} title={system} />
                    </div>
                }
                title={<span title={server.name}>{server.name}</span>}
                subtitle={
                    <span className="font-mono" title={server.is_local ? system : address}>
                        {server.is_local ? 'This machine' : server.host}
                    </span>
                }
            >
                <div className="flex shrink-0 items-center gap-2">
                    <Usage name="CPU" kind="cpu" percent={server.cpu_percent} />
                    <Usage
                        name="Memory"
                        kind="mem"
                        percent={server.memory_percent}
                        detail={
                            server.mem_used != null && server.mem_total
                                ? formatMemoryPair(server.mem_used, server.mem_total)
                                : undefined
                        }
                    />
                    <button
                        type="button"
                        onClick={onContextMenu}
                        className="z-10 flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40 focus-visible:outline-none"
                        aria-label={`Actions for ${server.name}`}
                        title="Actions"
                    >
                        <MoreVertical className="size-4" />
                    </button>
                </div>
            </CardHeader>

            <CardBody>{system}</CardBody>

            <CardFooter at={server.updated_at ?? server.created_at}>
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
            </CardFooter>
        </div>
    );
}
