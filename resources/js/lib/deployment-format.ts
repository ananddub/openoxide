export type DeploymentTone = 'success' | 'running' | 'queued' | 'failed' | 'cancelled';

export const TONE_STYLE: Record<DeploymentTone, { pill: string; dot: string; label: string; pulse: boolean }> = {
    success: {
        pill: 'border-success-border bg-success-bg text-success',
        dot: 'bg-success-solid',
        label: 'Success',
        pulse: false,
    },
    running: { pill: 'border-info-border bg-info-bg text-info', dot: 'bg-info-solid', label: 'Running', pulse: true },
    queued: {
        pill: 'border-warning-border bg-warning-bg text-warning',
        dot: 'bg-warning-solid',
        label: 'Queued',
        pulse: true,
    },
    failed: {
        pill: 'border-danger-border bg-danger-bg text-danger',
        dot: 'bg-danger-solid',
        label: 'Failed',
        pulse: false,
    },
    cancelled: {
        pill: 'border-neutral-border bg-neutral-bg text-neutral',
        dot: 'bg-neutral-solid',
        label: 'Cancelled',
        pulse: false,
    },
};

export function deploymentTone(status: string | null | undefined): DeploymentTone {
    const s = (status || '').toUpperCase();
    if (s.includes('CANCEL') || s.includes('STOPPED')) return 'cancelled';
    if (['ERROR', 'FAIL', 'CRASH'].some((k) => s.includes(k))) return 'failed';
    if (['QUEUE', 'PENDING'].some((k) => s.includes(k))) return 'queued';
    if (['BUILDING', 'PREPARING', 'STARTING', 'DEPLOYING', 'RUNNING'].some((k) => s.includes(k))) return 'running';
    if (['DONE', 'HEALTHY', 'SUCCESS', 'SUCCEEDED', 'DEPLOYED'].some((k) => s.includes(k))) return 'success';
    return 'queued';
}

/** The service status a deployment implies; a running deployment is a build, never a running service. */
export function serviceStatusForDeployment(status: string | null | undefined): string {
    const raw = (status || '').toLowerCase();
    switch (deploymentTone(status)) {
        case 'running':
            return /deploy|start/.test(raw) ? 'deploying' : 'building';
        case 'queued':
            return 'queued';
        case 'failed':
            return 'failed';
        default:
            return raw;
    }
}

export function formatWhen(raw?: string | null): string {
    if (!raw) return '—';
    const ms = new Date(raw).getTime();
    if (Number.isNaN(ms)) return raw;
    const diff = Math.max(0, Date.now() - ms);
    if (diff < 60_000) return 'Just now';
    if (diff < 3_600_000) return `${Math.floor(diff / 60_000)}m ago`;
    if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)}h ago`;
    if (diff < 7 * 86_400_000) return `${Math.floor(diff / 86_400_000)}d ago`;
    return new Date(ms).toLocaleDateString(undefined, { day: 'numeric', month: 'short', year: 'numeric' });
}

export function fullDate(raw?: string | null): string | undefined {
    if (!raw) return undefined;
    const d = new Date(raw);
    return Number.isNaN(d.getTime()) ? raw : d.toLocaleString();
}

export function formatDuration(start?: string | null, end?: string | null): string {
    if (!start || !end) return '—';
    const secs = Math.round((new Date(end).getTime() - new Date(start).getTime()) / 1000);
    if (!Number.isFinite(secs) || secs < 0) return '—';
    if (secs < 60) return `${secs}s`;
    const m = Math.floor(secs / 60);
    if (m < 60) return `${m}m ${secs % 60}s`;
    return `${Math.floor(m / 60)}h ${m % 60}m`;
}
