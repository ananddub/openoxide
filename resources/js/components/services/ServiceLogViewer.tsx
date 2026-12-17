import { Boxes, Download, Loader2, RefreshCw } from 'lucide-react';
import { useCallback, useEffect, useRef, useState } from 'react';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import type { LiveContainer } from '../shared/liveContainers';
import { ServiceIcon } from '../shared/ServiceIcon';
import { SearchSelect, type SearchSelectOption } from '../ui/search-select';
import { LogViewer } from './LogViewer';
import { loadSwarmTasks, type SwarmTask, taskSlot } from './swarm/api';

interface LoggedService {
    id: number;
    name: string;
    kind: string;
    compose_type: string | null;
    compose_yaml: string | null;
    repo_url?: string | null;
    source_type?: string | null;
    deploy_mode?: 'standalone' | 'swarm';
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
    const [selected, setSelected] = useState(ALL_OPTION);
    const [missing, setMissing] = useState(false);
    const [error, setError] = useState<string | null>(null);
    const container = selected.value;
    // A Swarm service's logs are gathered from every node; one replica can be picked out of them.
    const swarm = service.deploy_mode === 'swarm' && service.kind !== 'compose';
    const [replica, setReplica] = useState('');
    const [replicas, setReplicas] = useState<SwarmTask[]>([]);
    useEffect(() => {
        if (!swarm) return;
        let live = true;
        const read = () =>
            void loadSwarmTasks(service.id).then((result) => {
                if (live && result.ok)
                    setReplicas(result.data.filter((t) => t.desired_state.toLowerCase() === 'running'));
            });
        read();
        const timer = setInterval(read, 15000);
        return () => {
            live = false;
            clearInterval(timer);
        };
    }, [swarm, service.id]);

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
            const params = new URLSearchParams();
            if (container !== ALL) params.set('container', container);
            if (swarm && replica) params.set('replica', replica);
            const query = params.size ? `?${params}` : '';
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
    }, [service.id, container, swarm, replica]);

    useEffect(() => {
        void fetchLogs();
        return () => {
            inFlight.current?.abort();
            inFlight.current = null;
        };
    }, [fetchLogs]);

    useEffect(() => {
        const timer = setInterval(() => void fetchLogs(), 5000);
        return () => clearInterval(timer);
    }, [fetchLogs]);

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
            live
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
                swarm ? (
                    <SearchSelect
                        aria-label="Replica"
                        className="h-8 w-44 rounded-md border-border bg-transparent px-2.5 font-mono text-xs shadow-none hover:bg-muted/60 data-popup-open:bg-muted/60"
                        searchPlaceholder="Search replicas…"
                        searchable
                        value={replica}
                        onValueChange={(value) => {
                            setLogs('');
                            setLoading(true);
                            setReplica(value);
                        }}
                        options={[
                            { value: '', label: 'All replicas', icon: <Boxes className="size-4" /> },
                            ...replicas.map((task) => ({
                                value: taskSlot(task),
                                label: `Replica ${taskSlot(task)} · ${task.node}`,
                            })),
                        ]}
                    />
                ) : (
                    service.kind === 'compose' && (
                        <SearchSelect
                            aria-label="Container"
                            className="h-8 w-44 rounded-md border-border bg-transparent px-2.5 font-mono text-xs shadow-none hover:bg-muted/60 data-popup-open:bg-muted/60"
                            searchable
                            searchPlaceholder="Search containers…"
                            value={container}
                            onValueChange={selectContainer}
                            options={[ALL_OPTION, ...options, ...(current ? [] : [selected])]}
                        />
                    )
                )
            }
            actions={
                <>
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
