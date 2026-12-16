import { router } from '@inertiajs/react';
import { useEcho } from '@laravel/echo-react';
import { useCallback, useEffect, useState } from 'react';
import { echoEnabled } from '../lib/reverb';
import type { AgentMetrics } from '../types/agent';

/** Without Echo nothing is pushed, so the page asks for fresh figures instead. */
const RELOAD_MS = 5_000;

type OnMetrics = (serverId: number, metrics: AgentMetrics) => void;

function Feed({ serverId, onMetrics }: { serverId: number; onMetrics: OnMetrics }) {
    useEcho<AgentMetrics>(`servers.${serverId}`, '.agent.metrics', (metrics) => onMetrics(serverId, metrics));
    return null;
}

/** The share of memory in use, or `null` before the server reports any. */
export function memoryPercent(metrics: Pick<AgentMetrics, 'mem_used' | 'mem_total'> | null): number | null {
    return metrics && metrics.mem_total > 0 ? (metrics.mem_used / metrics.mem_total) * 100 : null;
}

/**
 * Host usage pushed once a second over the private `servers.{id}` channel. Render `feeds`;
 * `metricsFor` answers `null` until a server has pushed. With `reload`, a page without Echo
 * re-fetches its `servers` prop instead.
 */
export function useLiveServerMetrics(serverIds: (number | null | undefined)[], reload = false) {
    const [servers, setServers] = useState<Record<number, AgentMetrics>>({});
    const onMetrics = useCallback<OnMetrics>((serverId, metrics) => {
        setServers((previous) => ({ ...previous, [serverId]: metrics }));
    }, []);

    const ids = [...new Set(serverIds.filter((id): id is number => id != null))];

    useEffect(() => {
        if (!reload || echoEnabled) return;
        const timer = window.setInterval(() => router.reload({ only: ['servers'] }), RELOAD_MS);
        return () => window.clearInterval(timer);
    }, [reload]);

    const feeds = echoEnabled ? ids.map((id) => <Feed key={id} serverId={id} onMetrics={onMetrics} />) : null;

    const metricsFor = (serverId: number | null | undefined) => (serverId == null ? null : (servers[serverId] ?? null));

    return { metrics: servers, metricsFor, feeds };
}
