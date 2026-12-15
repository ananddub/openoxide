import { router } from '@inertiajs/react';
import { Ban, Loader2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { useRetained } from '../../hooks/useRetained';
import { formatDuration, formatWhen, fullDate } from '../../lib/deployment-format';
import { LogViewer } from '../services/LogViewer';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { StatusBadge } from '../ui/table';

interface ScheduleRun {
    id: number;
    status: 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled';
    started_at: string | null;
    finished_at: string | null;
    exit_code: number | null;
    output: string | null;
    created_at: string;
}

const TONE = {
    queued: 'warning',
    running: 'info',
    succeeded: 'success',
    failed: 'danger',
    cancelled: 'neutral',
} as const;

export function isScheduleActive(status: string | null): boolean {
    return status === 'queued' || status === 'running';
}

export function cancelSchedule(scheduleId: number) {
    router.post(`/schedules/${scheduleId}/cancellations`, {}, { preserveScroll: true, preserveState: true });
}

export function ScheduleHistorySheet({
    schedule,
    onClose,
}: {
    schedule: { id: number; name: string; last_status: string | null } | null;
    onClose: () => void;
}) {
    const [runs, setRuns] = useState<ScheduleRun[]>();
    const [nextToken, setNextToken] = useState<string | null>(null);
    const [older, setOlder] = useState<ScheduleRun[]>([]);
    const [error, setError] = useState('');
    const id = schedule?.id;
    const shown = useRetained(schedule);
    const active = runs?.some((run) => isScheduleActive(run.status)) || isScheduleActive(schedule?.last_status ?? null);

    useEffect(() => {
        setRuns(undefined);
        setOlder([]);
        setNextToken(null);
        setError('');
    }, [shown?.id]);

    const fetchPage = async (token?: string) => {
        const query = token ? `?page_token=${encodeURIComponent(token)}` : '';
        const response = await fetch(`/schedules/${id}/runs${query}`, {
            headers: { Accept: 'application/json' },
            cache: 'no-store',
        });
        if (!response.ok) throw new Error();
        return (await response.json()) as {
            results: ScheduleRun[];
            next_page_token: string | null;
        };
    };

    useEffect(() => {
        if (!id) return;
        let current = true;
        const load = () =>
            fetchPage()
                .then((page) => {
                    if (!current) return;
                    setRuns(page.results);
                    setNextToken((token) => token ?? page.next_page_token);
                })
                .catch(() => current && setError('Could not load the run history.'));
        void load();
        const timer = active ? window.setInterval(load, 2000) : undefined;
        return () => {
            current = false;
            window.clearInterval(timer);
        };
    }, [id, active, schedule?.last_status]);

    // The list behind the sheet shows the same status.
    useEffect(() => {
        if (!id || !isScheduleActive(schedule?.last_status ?? null)) return;
        const timer = window.setInterval(() => router.reload({ only: ['schedules'] }), 3000);
        return () => window.clearInterval(timer);
    }, [id, schedule?.last_status]);

    const loadOlder = async () => {
        if (!nextToken) return;
        const page = await fetchPage(nextToken);
        setOlder((rows) => [...rows, ...page.results]);
        setNextToken(page.next_page_token);
    };

    const rows = [...(runs ?? []), ...older.filter((run) => !runs?.some((r) => r.id === run.id))];

    return (
        <Sheet open={!!schedule} onOpenChange={(open) => !open && onClose()}>
            <SheetContent side="right" className="sm:data-[side=right]:max-w-[760px]">
                <SheetHeader>
                    <SheetTitle>Run history — {shown?.name}</SheetTitle>
                    <SheetDescription>The last 100 runs are kept.</SheetDescription>
                </SheetHeader>
                <div className="flex-1 space-y-3 overflow-y-auto px-6 py-4">
                    {error && <p className="text-xs text-destructive">{error}</p>}
                    {!runs && !error && (
                        <p className="flex items-center gap-2 text-xs text-muted-foreground">
                            <Loader2 className="size-3.5 animate-spin" /> Loading…
                        </p>
                    )}
                    {runs?.length === 0 && <p className="text-xs text-muted-foreground">No runs yet.</p>}
                    {rows.map((run, index) => (
                        <div key={run.id} data-testid="schedule-run" className="rounded-lg border bg-card p-3">
                            <div className="flex items-center justify-between gap-2">
                                <StatusBadge tone={TONE[run.status]}>
                                    <span className="capitalize">{run.status}</span>
                                </StatusBadge>
                                {isScheduleActive(run.status) && schedule && (
                                    <Button
                                        type="button"
                                        variant="outline"
                                        size="sm"
                                        onClick={() => cancelSchedule(schedule.id)}
                                    >
                                        <Ban /> Cancel
                                    </Button>
                                )}
                            </div>
                            <dl className="mt-2 grid grid-cols-2 gap-x-3 gap-y-1 text-xs text-muted-foreground">
                                <div title={fullDate(run.started_at ?? run.created_at)}>
                                    Started: {formatWhen(run.started_at)}
                                </div>
                                <div title={fullDate(run.finished_at)}>Finished: {formatWhen(run.finished_at)}</div>
                                <div>Duration: {formatDuration(run.started_at, run.finished_at)}</div>
                                <div>Exit code: {run.exit_code ?? '—'}</div>
                            </dl>
                            {run.output && (
                                <details open={index === 0} className="mt-2">
                                    <summary className="cursor-pointer text-xs text-muted-foreground">Output</summary>
                                    <LogViewer
                                        logs={run.output}
                                        emptyText="No output."
                                        className="mt-1 overflow-hidden rounded-md border"
                                        bodyClassName="max-h-48"
                                    />
                                </details>
                            )}
                        </div>
                    ))}
                    {nextToken && (
                        <Button type="button" variant="outline" size="sm" onClick={() => void loadOlder()}>
                            Load older runs
                        </Button>
                    )}
                </div>
            </SheetContent>
        </Sheet>
    );
}
