/** Direct container usage as measured by the agent (`docker stats`). */
export interface ServiceStats {
    cpu_percent: number;
    mem_used: number;
    mem_limit: number;
}

export interface ServiceStatsFields {
    stats_cpu_percent?: number | null;
    stats_mem_used?: number | null;
    stats_mem_limit?: number | null;
    stats_at?: string | null;
}

/** Stats older than this are treated as unavailable (agent offline or container gone). */
const STALE_AFTER_MS = 120_000;

export function statsFromService(service: ServiceStatsFields): ServiceStats | null {
    if (service.stats_cpu_percent == null || service.stats_mem_used == null || !service.stats_at) return null;
    const measuredAt = new Date(service.stats_at).getTime();
    if (!Number.isNaN(measuredAt) && Date.now() - measuredAt > STALE_AFTER_MS) return null;
    return {
        cpu_percent: service.stats_cpu_percent,
        mem_used: service.stats_mem_used,
        mem_limit: service.stats_mem_limit ?? 0,
    };
}

export function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    const units = ['KB', 'MB', 'GB', 'TB'];
    let value = bytes / 1024;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
        value /= 1024;
        unit += 1;
    }
    return `${value >= 100 ? Math.round(value) : value.toFixed(1)} ${units[unit]}`;
}

/** `3.1 / 8.0 GB`: the unit is written once when both sides share it. */
export function formatMemoryPair(used: number, total: number): string {
    const [usedValue, usedUnit] = formatBytes(used).split(' ');
    const [totalValue, totalUnit] = formatBytes(total).split(' ');
    return usedUnit === totalUnit
        ? `${usedValue} / ${totalValue} ${totalUnit}`
        : `${usedValue} ${usedUnit} / ${totalValue} ${totalUnit}`;
}

/** Bytes for a configured limit spelled the way Docker accepts it: `512m`, `1g`, `1.5GB`. */
function parseMemoryLimit(limit: string): number | null {
    const match = /^(\d*\.?\d+)\s*(?:([kmg])i?b?|b)?$/i.exec(limit.trim());
    if (!match) return null;
    const power = match[2] ? 'kmg'.indexOf(match[2].toLowerCase()) + 1 : 0;
    return Number(match[1]) * 1024 ** power;
}

/**
 * The cap the container is really running under. Docker reports the host's total RAM as the limit of an
 * unlimited container, so a measured limit only counts when the service configures one at least that large.
 */
export function memoryCap(stats: ServiceStats, configured: string | null | undefined): number | null {
    const bytes = configured ? parseMemoryLimit(configured) : null;
    return bytes && stats.mem_limit > 0 && stats.mem_limit <= bytes * 1.01 ? stats.mem_limit : null;
}

/** `8.4 MB`, or `8.4 MB / 512 MB` under a limit. */
export function formatMemory(stats: ServiceStats, configured: string | null | undefined): string {
    const cap = memoryCap(stats, configured);
    return cap ? `${formatBytes(stats.mem_used)} / ${formatBytes(cap)}` : formatBytes(stats.mem_used);
}

export function formatCpu(percent: number): string {
    return `${percent >= 10 ? Math.round(percent) : percent.toFixed(1)}%`;
}

/** `8.4 MB / 512 MB` for a measured container, whose limit is the configured one (`0` when unlimited). */
export function formatContainerMemory(used: number, limit: number): string {
    return limit > 0 ? `${formatBytes(used)} / ${formatBytes(limit)}` : formatBytes(used);
}

/** `CPU 1.2% · MEM 128 MB` */
export function describeStats(stats: ServiceStats): string {
    return `CPU ${formatCpu(stats.cpu_percent)} · MEM ${formatBytes(stats.mem_used)}`;
}
