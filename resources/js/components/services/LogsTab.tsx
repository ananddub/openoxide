import { Download, Loader2, Radio, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { cn } from '../../lib/utils';
import { SectionHeader } from '../ListKit';
import { LogViewer } from './LogViewer';
import type { ServiceDetail } from './types';

const ICON_BTN =
    'flex size-7 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground disabled:cursor-default disabled:opacity-40';

export function LogsTab({ service }: { service: ServiceDetail }) {
    const [logs, setLogs] = useState('');
    const [loading, setLoading] = useState(true);
    const [isLive, setIsLive] = useState(true);

    // One request at a time, so a slow response can never overwrite a newer one.
    const inFlight = useRef<AbortController | null>(null);

    const fetchLogs = useCallback(async () => {
        if (inFlight.current) return;
        const request = new AbortController();
        inFlight.current = request;
        try {
            const res = await fetch(`/services/${service.id}/logs`, {
                headers: { Accept: 'application/json' },
                signal: request.signal,
            });
            if (res.ok) {
                const data = (await res.json()) as { logs?: string };
                if (!request.signal.aborted) setLogs(data.logs || '');
            }
        } catch {
            // Keep existing logs on transient failure
        } finally {
            if (inFlight.current === request) {
                inFlight.current = null;
                setLoading(false);
            }
        }
    }, [service.id]);

    useEffect(() => {
        void fetchLogs();
        return () => {
            inFlight.current?.abort();
            inFlight.current = null;
        };
    }, [fetchLogs]);

    useEffect(() => {
        if (!isLive) return;
        const timer = setInterval(() => void fetchLogs(), 5000);
        return () => clearInterval(timer);
    }, [isLive, fetchLogs]);

    const handleDownload = () => {
        const blob = new Blob([logs], { type: 'text/plain;charset=utf-8' });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = `${service.name}-logs.txt`;
        a.click();
        URL.revokeObjectURL(url);
    };

    return (
        <div className="flex min-h-0 w-full flex-1 flex-col gap-5">
            <SectionHeader title="Logs" description="Live container output streamed from the server." />

            <LogViewer
                logs={logs}
                live={isLive}
                className="w-full flex-1 overflow-hidden rounded-xl border border-border bg-card"
                emptyText={
                    loading ? (
                        <span className="flex items-center gap-2">
                            <Loader2 className="size-3.5 animate-spin" />
                            Connecting to '{service.name}' log stream...
                        </span>
                    ) : (
                        `No log entries for '${service.name}'. The container may be stopped or still starting.`
                    )
                }
                actions={
                    <>
                        <button
                            type="button"
                            onClick={() => setIsLive((v) => !v)}
                            aria-pressed={isLive}
                            className={cn(
                                'flex h-7 cursor-pointer items-center gap-1.5 rounded-md border px-2 text-[11px] font-medium transition-colors',
                                isLive
                                    ? 'border-emerald-500/30 text-emerald-700 dark:text-emerald-400'
                                    : 'border-border text-muted-foreground hover:text-foreground',
                            )}
                        >
                            <Radio className={cn('size-3', isLive && 'animate-pulse')} />
                            {isLive ? 'Live' : 'Paused'}
                        </button>
                        <button
                            type="button"
                            onClick={() => void fetchLogs()}
                            aria-label="Reload logs"
                            className={ICON_BTN}
                        >
                            <RefreshCw className="size-3.5" />
                        </button>
                        <button
                            type="button"
                            onClick={handleDownload}
                            disabled={!logs}
                            aria-label="Download logs"
                            className={ICON_BTN}
                        >
                            <Download className="size-3.5" />
                        </button>
                    </>
                }
            />
        </div>
    );
}
