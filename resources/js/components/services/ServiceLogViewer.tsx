import { Boxes, Download, Loader2, Radio, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { cn } from '../../lib/utils';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import type { LiveContainer } from '../shared/liveContainers';
import { ServiceIcon } from '../shared/ServiceIcon';
import { SearchSelect, type SearchSelectOption } from '../ui/search-select';
import { LogViewer } from './LogViewer';

interface LoggedService {
    id: number;
    name: string;
    kind: string;
    compose_type: string | null;
    compose_yaml: string | null;
    repo_url?: string | null;
    source_type?: string | null;
}

const ICON_BTN =
    'flex size-7 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted/60 hover:text-foreground disabled:cursor-default disabled:opacity-40';

const ALL = '';
const ALL_OPTION: SearchSelectOption = {
    value: ALL,
    label: 'All containers',
    icon: <Boxes className="size-4" />,
};

/**
 * One choice per container, or per compose service of a Swarm stack, whose task containers are
 * replaced under new names. Options read as the compose service; the value stays what Docker knows.
 */
function containerOptions(service: LoggedService, containers: LiveContainer[]): SearchSelectOption[] {
    const swarm = service.compose_type?.toUpperCase() === 'STACK';
    const images = new Map(parseComposeServiceNames(pastedCompose(service)).map((s) => [s.name, s.image]));
    const sources = new Map(containers.map((c) => [swarm ? (c.service ?? c.name) : c.name, c.service ?? c.name]));
    const names = [...sources.values()];

    return [...sources]
        .map(([value, name]) => {
            const replicated = names.indexOf(name) !== names.lastIndexOf(name);
            return {
                value,
                label: replicated ? `${name} (${value.replace(`${service.id}-${name}-`, '')})` : name,
                icon: (
                    <ServiceIcon
                        key={name}
                        service={{ kind: 'compose', name, image: images.get(name) }}
                        className="size-4"
                    />
                ),
            };
        })
        .sort((a, b) => a.label.localeCompare(b.label, undefined, { numeric: true }));
}

/** A service's polled container output, narrowable to one container of a compose stack. */
export function ServiceLogViewer({
    service,
    containers,
    className,
}: {
    service: LoggedService;
    /** `null` while the server has not answered, or cannot be reached. */
    containers: LiveContainer[] | null;
    className?: string;
}) {
    const [logs, setLogs] = useState('');
    const [loading, setLoading] = useState(true);
    const [isLive, setIsLive] = useState(true);
    const [selected, setSelected] = useState(ALL_OPTION);
    const [missing, setMissing] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const container = selected.value;

    const options = containerOptions(service, containers ?? []);
    // A choice stays listed while its container is being recreated or the server is unreachable.
    const current = [ALL_OPTION, ...options].find((o) => o.value === container);
    const source = container === ALL ? service.name : (current ?? selected).label;

    // One request at a time, so a slow response can never overwrite a newer one.
    const inFlight = useRef<AbortController | null>(null);

    const fetchLogs = useCallback(async () => {
        if (inFlight.current) return;
        const request = new AbortController();
        inFlight.current = request;
        try {
            const query = container === ALL ? '' : `?${new URLSearchParams({ container })}`;
            const res = await fetch(`/services/${service.id}/logs${query}`, {
                headers: { Accept: 'application/json' },
                signal: request.signal,
            });
            if (res.ok) {
                const data = (await res.json()) as { logs?: string };
                if (!request.signal.aborted) {
                    setLogs(data.logs || '');
                    setMissing(false);
                    setError(null);
                }
            } else if (res.status === 404 && !request.signal.aborted) {
                setLogs('');
                setMissing(true);
            } else {
                const data = (await res.json()) as { message?: string };
                if (!request.signal.aborted) setError(data.message ?? 'Failed to fetch logs.');
            }
        } catch {
            // Output already shown stays through a transient failure.
            if (!request.signal.aborted) setError('Failed to fetch logs.');
        } finally {
            if (inFlight.current === request) {
                inFlight.current = null;
                setLoading(false);
            }
        }
    }, [service.id, container]);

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

    const selectContainer = (value: string) => {
        const next = [ALL_OPTION, ...options].find((o) => o.value === value);
        if (!next || value === container) return;
        setLogs('');
        setMissing(false);
        setError(null);
        setLoading(true);
        setSelected(next);
    };

    const handleDownload = () => {
        const blob = new Blob([logs], { type: 'text/plain;charset=utf-8' });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = `${source}-logs.txt`;
        a.click();
        URL.revokeObjectURL(url);
    };

    return (
        <LogViewer
            logs={logs}
            live={isLive}
            className={className}
            emptyText={
                loading ? (
                    <span className="flex items-center gap-2">
                        <Loader2 className="size-3.5 animate-spin" />
                        Connecting to '{source}' log stream...
                    </span>
                ) : missing ? (
                    `'${source}' is not running in this stack. Its logs return when it does.`
                ) : (
                    (error ?? `No log entries for '${source}'. The container may be stopped or still starting.`)
                )
            }
            filter={
                service.kind === 'compose' && (
                    <SearchSelect
                        variant="toolbar"
                        searchable
                        active={container !== ALL}
                        aria-label="Container"
                        searchPlaceholder="Search containers…"
                        value={container}
                        onValueChange={selectContainer}
                        options={[ALL_OPTION, ...options, ...(current ? [] : [selected])]}
                    />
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
    );
}
