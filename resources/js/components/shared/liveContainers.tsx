import { useHttp } from '@inertiajs/react';
import { useEcho } from '@laravel/echo-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { echoEnabled } from '../../lib/reverb';
import type { ServiceStats } from './serviceStats';

export interface LiveContainer {
    service_id: number;
    name: string;
    service: string | null;
    state: string;
    started_at: string | null;
    cpu_percent: number | null;
    mem_used: number | null;
    /** `0` when unlimited. */
    mem_limit: number;
}

interface Sample {
    sequence: number;
    part: number;
    parts: number;
    containers: LiveContainer[];
}

type OnContainers = (serverId: number, containers: LiveContainer[] | null) => void;

const POLL_MS = 5_000;
/** Broadcasts older than this mean the push channel is down, so the page polls instead. */
const PUSH_STALE_MS = 12_000;

function Push({ serverId, onSample }: { serverId: number; onSample: (containers: LiveContainer[]) => void }) {
    const pending = useRef<{ sequence: number; containers: LiveContainer[] }>({ sequence: -1, containers: [] });
    useEcho<Sample>(`servers.${serverId}`, '.containers.sampled', (sample) => {
        if (sample.part === 0) pending.current = { sequence: sample.sequence, containers: [] };
        if (pending.current.sequence !== sample.sequence) return;
        pending.current.containers.push(...sample.containers);
        if (sample.part === sample.parts - 1) onSample(pending.current.containers);
    });
    return null;
}

function ServerFeed({ serverId, onContainers }: { serverId: number; onContainers: OnContainers }) {
    const http = useHttp<Record<string, never>, { containers: LiveContainer[] }>({});
    const pushedAt = useRef(0);
    const polling = useRef(false);

    useEffect(() => {
        const load = () => {
            if (polling.current || Date.now() - pushedAt.current < PUSH_STALE_MS) return;
            polling.current = true;
            // A push that arrived while the request was in flight is newer than its answer.
            const settle = (containers: LiveContainer[] | null) => {
                if (Date.now() - pushedAt.current >= PUSH_STALE_MS) onContainers(serverId, containers);
            };
            void http
                .get(`/servers/${serverId}/containers`, {
                    onSuccess: (response) => settle(response.containers),
                    onHttpException: () => settle(null),
                    onNetworkError: () => settle(null),
                })
                .catch(() => settle(null))
                .finally(() => {
                    polling.current = false;
                });
        };
        load();
        const timer = setInterval(load, POLL_MS);
        return () => clearInterval(timer);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [serverId]);

    const onSample = useCallback(
        (containers: LiveContainer[]) => {
            pushedAt.current = Date.now();
            onContainers(serverId, containers);
        },
        [serverId, onContainers],
    );

    return echoEnabled ? <Push serverId={serverId} onSample={onSample} /> : null;
}

/**
 * Live containers of the given servers, pushed over Echo with polling as the fallback.
 * Render `feeds`; `containersFor` answers `null` while a server has not reported or cannot be reached.
 */
export function useLiveContainers(serverIds: (number | null)[]) {
    const [servers, setServers] = useState<Record<number, LiveContainer[] | null>>({});

    const onContainers = useCallback<OnContainers>((serverId, containers) => {
        setServers((previous) => ({ ...previous, [serverId]: containers }));
    }, []);

    const feeds = [...new Set(serverIds.filter((id) => id !== null))].map((id) => (
        <ServerFeed key={id} serverId={id} onContainers={onContainers} />
    ));

    const containersFor = (service: { id: number; server_id: number | null }): LiveContainer[] | null =>
        (service.server_id === null ? null : servers[service.server_id])?.filter((c) => c.service_id === service.id) ??
        null;

    const serverContainers = (serverId: number | null | undefined): LiveContainer[] | null =>
        serverId == null ? null : (servers[serverId] ?? null);

    return { containersFor, serverContainers, feeds };
}

/** Combined usage of the running containers; the limit is only known when every one of them is capped. */
export function sumUsage(containers: LiveContainer[]): ServiceStats | null {
    const measured = containers.filter((c) => c.cpu_percent !== null && c.mem_used !== null);
    if (measured.length === 0) return null;
    return {
        cpu_percent: measured.reduce((sum, c) => sum + (c.cpu_percent ?? 0), 0),
        mem_used: measured.reduce((sum, c) => sum + (c.mem_used ?? 0), 0),
        mem_limit: measured.every((c) => c.mem_limit > 0) ? measured.reduce((sum, c) => sum + c.mem_limit, 0) : 0,
    };
}

/**
 * The status to show for a service: what Docker reports now, unless the panel is itself in the middle
 * of an operation.
 */
export function liveStatus(status: string, containers: LiveContainer[] | null, deploying = false): string {
    const recorded = status.toLowerCase();
    if (!containers || deploying || /stopping|cancelling|deploying|building|starting/.test(recorded)) return status;
    if (containers.length === 0) return /running|active|healthy/.test(recorded) ? 'stopped' : status;
    const running = containers.filter((c) => c.state === 'running').length;
    if (running === containers.length) return 'running';
    if (containers.some((c) => c.state === 'restarting')) return 'restarting';
    // One-off compose containers exit successfully and leave the stack partly running.
    return running > 0 ? 'running' : 'stopped';
}
