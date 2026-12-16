import { createContext, useContext, useSyncExternalStore } from 'react';
import { type LiveContainer, sumUsage } from '../shared/liveContainers';
import { statusToneFor } from './serviceStatus';
import { formatBytes, formatContainerMemory, formatCpu } from '../shared/serviceStats';

/** This service's containers; `null` while the server has not answered, or cannot be reached. */
export const ContainerStatesContext = createContext<LiveContainer[] | null>(null);

const listeners = new Set<() => void>();
let ticker: ReturnType<typeof setInterval> | undefined;
let now = Date.now();

function subscribe(listener: () => void) {
    listeners.add(listener);
    now = Date.now();
    ticker ??= setInterval(() => {
        now = Date.now();
        listeners.forEach((notify) => notify());
    }, 1000);

    return () => {
        listeners.delete(listener);
        if (listeners.size === 0) {
            clearInterval(ticker);
            ticker = undefined;
        }
    };
}

/** The current time, advanced every second by one interval shared by all subscribers. */
export function useNow(): number {
    return useSyncExternalStore(
        subscribe,
        () => now,
        () => now,
    );
}

/** `12s`, `4m 08s`, `2h 14m 05s`, `3d 04h` */
export function formatUptime(milliseconds: number): string {
    const total = Math.max(0, Math.floor(milliseconds / 1000));
    const pad = (value: number) => String(value).padStart(2, '0');
    const days = Math.floor(total / 86_400);
    const hours = Math.floor(total / 3600) % 24;
    const minutes = Math.floor(total / 60) % 60;
    const seconds = total % 60;
    if (days) return `${days}d ${pad(hours)}h`;
    if (hours) return `${hours}h ${pad(minutes)}m ${pad(seconds)}s`;
    if (minutes) return `${minutes}m ${pad(seconds)}s`;
    return `${seconds}s`;
}

/** What is known about one node's containers: the whole service when `composeService` is `null`. */
export function useContainerSummary(composeService: string | null, stackStatus: string) {
    const containers = useContext(ContainerStatesContext);
    const replicas = containers?.filter((c) => composeService === null || c.service === composeService);
    const container = replicas?.find((c) => c.state === 'running') ?? replicas?.[0];
    // Without an answer from the server, the stack's recorded status is the best there is.
    const stackTone = statusToneFor(stackStatus);
    // A build, deploy or failure on the stack outranks whatever the old containers are still doing.
    const stackLeads = stackTone === 'busy' || (stackTone === 'bad' && container?.state !== 'running');
    const status = containers && !stackLeads ? (container?.state ?? 'not running') : stackStatus || 'idle';
    const startedAt = container?.started_at ? Date.parse(container.started_at) : Number.NaN;
    const stats = sumUsage(replicas ?? []);
    const usage = stats
        ? {
              cpu: formatCpu(stats.cpu_percent),
              mem: formatBytes(stats.mem_used),
              breakdown: (replicas ?? [])
                  .filter((c) => c.mem_used !== null)
                  .map(
                      (c) =>
                          `${c.name}: ${formatCpu(c.cpu_percent ?? 0)} · ${formatContainerMemory(c.mem_used ?? 0, c.mem_limit)}`,
                  )
                  .join('\n'),
          }
        : undefined;

    return {
        status,
        statusLabel: status.charAt(0).toUpperCase() + status.slice(1),
        since: Number.isNaN(startedAt) ? null : startedAt,
        usage,
        containerName: container?.name,
    };
}
