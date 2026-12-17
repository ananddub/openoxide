import { FitAddon } from '@xterm/addon-fit';
import { type ITheme, Terminal } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { Eraser, Maximize2, Minimize2, RotateCw, Terminal as TerminalIcon, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button } from './ui/button';
import { SearchSelect } from './ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from './ui/sheet';
import { ServiceIcon } from './shared/ServiceIcon';
import { csrfToken } from '../lib/csrfToken';
import { cn } from '../lib/utils';
import { SlidingGroup } from './ListKit';

export interface ServerTarget {
    id: number;
    name: string;
    host: string;
    port: number;
    username: string;
}

export interface ContainerTarget {
    id: number;
    name: string;
    containerName: string;
    /** The services of a compose stack; empty for anything else. */
    composeServices?: string[];
    /** Compose service name → image reference, for rendering container icons. */
    composeImages?: Record<string, string>;
    /** The compose service to open first. */
    composeService?: string;
    /** The running tasks of a Swarm service, one shell each; the first is opened. */
    swarmTasks?: { id: string; label: string }[];
}

// xterm's default ANSI colors assume a dark background; yellow and white vanish on a light one.
const LIGHT_ANSI = {
    black: '#171717',
    red: '#c4232b',
    green: '#1f7a34',
    yellow: '#8a5a00',
    blue: '#0060d1',
    magenta: '#8e2fb0',
    cyan: '#0f7280',
    white: '#6e6e6e',
    brightBlack: '#525252',
    brightRed: '#d93036',
    brightGreen: '#28883d',
    brightYellow: '#9a6700',
    brightBlue: '#0070f3',
    brightMagenta: '#a23dc7',
    brightCyan: '#13808f',
    brightWhite: '#404040',
};

function terminalTheme(surface: HTMLElement): ITheme {
    const { color, backgroundColor } = getComputedStyle(surface);
    const dark = document.documentElement.classList.contains('dark');

    return {
        ...(dark ? {} : LIGHT_ANSI),
        background: backgroundColor,
        foreground: color,
        cursor: color,
        cursorAccent: backgroundColor,
        selectionBackground: 'rgba(128, 128, 128, 0.3)',
    };
}

const STATUS = {
    connecting: {
        label: 'Connecting',
        dot: 'animate-pulse bg-warning-solid',
    },
    connected: {
        label: 'Connected',
        dot: 'bg-success-solid',
    },
    closed: {
        label: 'Session closed',
        dot: 'bg-neutral-solid',
    },
    error: {
        label: 'Failed',
        dot: 'bg-danger-solid',
    },
};

export function ServerTerminalModal({
    server,
    container,
    onClose,
}: {
    server: ServerTarget | null;
    container?: ContainerTarget | null;
    onClose: () => void;
}) {
    const key = server ? `${server.id}:${container?.id ?? 'host'}:${container?.composeService ?? ''}` : null;
    const [shown, setShown] = useState<{ key: string; server: ServerTarget; container: ContainerTarget | null } | null>(
        null,
    );
    // Keep the last target so the sheet content survives its slide-out after the caller clears it.
    if (server && key && shown?.key !== key) {
        setShown({ key, server, container: container ?? null });
    }

    // The lazy chunk mounts this already "open"; let one closed frame paint first so the first open slides in too.
    const [ready, setReady] = useState(false);
    useEffect(() => {
        const timer = window.setTimeout(() => setReady(true), 50);
        return () => window.clearTimeout(timer);
    }, []);

    const [expanded, setExpanded] = useState(false);

    return (
        <Sheet open={server !== null && ready} onOpenChange={(open) => !open && onClose()}>
            <SheetContent
                side="right"
                showCloseButton={false}
                className={cn(
                    'w-full gap-0 overflow-hidden transition-[translate,opacity,max-width] duration-300 ease-[cubic-bezier(0.32,0.72,0,1)] motion-reduce:transition-none',
                    expanded ? 'sm:data-[side=right]:max-w-[calc(100vw-1.5rem)]' : 'sm:data-[side=right]:max-w-[920px]',
                )}
            >
                {shown && (
                    <TerminalSession
                        key={shown.key}
                        server={shown.server}
                        container={shown.container}
                        expanded={expanded}
                        onToggleExpanded={() => setExpanded((v) => !v)}
                        onClose={onClose}
                    />
                )}
            </SheetContent>
        </Sheet>
    );
}

function TerminalSession({
    server,
    container,
    expanded,
    onToggleExpanded,
    onClose,
}: {
    server: ServerTarget;
    container: ContainerTarget | null;
    expanded: boolean;
    onToggleExpanded: () => void;
    onClose: () => void;
}) {
    const containerRef = useRef<HTMLDivElement | null>(null);
    const termRef = useRef<Terminal | null>(null);
    const [attempt, setAttempt] = useState(0);
    const [shell, setShell] = useState<'bash' | 'sh'>('bash');
    const composeServices = container?.composeServices ?? [];
    const [composeService, setComposeService] = useState(container?.composeService ?? composeServices[0]);
    const swarmTasks = container?.swarmTasks ?? [];
    const [taskId, setTaskId] = useState(swarmTasks[0]?.id);
    const [status, setStatus] = useState<'connecting' | 'connected' | 'closed' | 'error'>('connecting');
    const [errorMsg, setErrorMsg] = useState<string | null>(null);

    const serverId = server.id;
    const containerId = container?.id;

    const fitRef = useRef<FitAddon | null>(null);

    // Refit once the width transition (300ms) has fully settled.
    useEffect(() => {
        const timer = window.setTimeout(() => {
            if (containerRef.current && containerRef.current.clientWidth > 0) fitRef.current?.fit();
        }, 320);
        return () => window.clearTimeout(timer);
    }, [expanded]);

    useEffect(() => {
        if (!containerRef.current) return;

        let cancelled = false;
        let ws: WebSocket | null = null;

        setStatus('connecting');
        setErrorMsg(null);

        const surface = containerRef.current.parentElement!;
        const term = new Terminal({
            cursorBlink: true,
            fontSize: 13,
            lineHeight: 1.2,
            fontFamily: "'Geist Mono', ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace",
            theme: terminalTheme(surface),
        });
        termRef.current = term;
        const fit = new FitAddon();
        term.loadAddon(fit);
        fitRef.current = fit;
        term.open(containerRef.current);
        const safeFit = () => {
            if (containerRef.current && containerRef.current.clientWidth > 0) fit.fit();
        };
        safeFit();
        // The sheet is still sliding in on first paint; refit once it settles.
        const settle = window.setTimeout(safeFit, 350);
        const sheet = surface.closest<HTMLElement>('[data-slot="sheet-content"]');
        const onSheetTransitionEnd = (event: TransitionEvent) => {
            if (event.target === sheet && event.propertyName === 'max-width') safeFit();
        };
        sheet?.addEventListener('transitionend', onSheetTransitionEnd);
        term.focus();

        const encoder = new TextEncoder();
        const dataSub = term.onData((data) => {
            if (ws && ws.readyState === WebSocket.OPEN) {
                ws.send(encoder.encode(data));
            }
        });
        const resizeSub = term.onResize(({ cols, rows }) => {
            if (ws && ws.readyState === WebSocket.OPEN) {
                ws.send(JSON.stringify({ type: 'resize', cols, rows }));
            }
        });

        const resizeObserver = new ResizeObserver(safeFit);
        resizeObserver.observe(containerRef.current);
        const themeObserver = new MutationObserver(() => {
            term.options.theme = terminalTheme(surface);
        });
        themeObserver.observe(document.documentElement, {
            attributeFilter: ['class', 'data-palette'],
        });

        void (async () => {
            try {
                const endpoint = container ? `/services/${container.id}/terminal` : `/servers/${server.id}/terminal`;
                const res = await fetch(endpoint, {
                    method: 'POST',
                    headers: {
                        'Content-Type': 'application/json',
                        Accept: 'application/json',
                        'X-XSRF-TOKEN': csrfToken(),
                    },
                    body: JSON.stringify({
                        cols: term.cols,
                        rows: term.rows,
                        shell,
                        service_name: composeService,
                        task_id: taskId,
                    }),
                });
                const json = (await res.json()) as {
                    ticket?: string;
                    message?: string;
                };
                if (cancelled) return;
                if (!res.ok || !json.ticket) {
                    setStatus('error');
                    setErrorMsg(
                        json.message ||
                            (container ? 'Failed to start container terminal' : 'Failed to start SSH terminal'),
                    );
                    return;
                }

                const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
                const wsUrl = `${scheme}://${window.location.host}/ws/terminal?ticket=${encodeURIComponent(json.ticket)}`;
                ws = new WebSocket(wsUrl);
                ws.binaryType = 'arraybuffer';

                ws.onopen = () => {
                    if (!cancelled) {
                        setStatus('connected');
                        term.focus();
                    }
                };

                ws.onmessage = (event) => {
                    if (event.data instanceof ArrayBuffer) {
                        term.write(new Uint8Array(event.data));
                    } else if (typeof event.data === 'string') {
                        term.write(event.data);
                    }
                };

                ws.onclose = () => {
                    if (!cancelled) {
                        setStatus((prev) => (prev === 'error' ? 'error' : 'closed'));
                    }
                };

                ws.onerror = () => {
                    if (!cancelled) {
                        setStatus('error');
                        setErrorMsg('Terminal WebSocket connection failed');
                    }
                };
            } catch (err) {
                if (!cancelled) {
                    setStatus('error');
                    setErrorMsg(err instanceof Error ? err.message : 'Connection failed');
                }
            }
        })();

        return () => {
            cancelled = true;
            window.clearTimeout(settle);
            sheet?.removeEventListener('transitionend', onSheetTransitionEnd);
            resizeObserver.disconnect();
            themeObserver.disconnect();
            termRef.current = null;
            dataSub.dispose();
            resizeSub.dispose();
            ws?.close();
            term.dispose();
        };
        // Keyed on the id so a page reload handing us a fresh object doesn't drop the session.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [serverId, containerId, composeService, taskId, shell, attempt]);

    const state = STATUS[status];
    const ended = status === 'closed' || status === 'error';
    const reconnect = () => setAttempt((n) => n + 1);

    const title = container ? container.name : server.name;
    const target = `${server.username}@${server.host}:${server.port}`;

    return (
        <>
            <SheetHeader className="gap-0 border-b border-border px-4 pt-3.5 pb-3 sm:px-5">
                <div className="flex items-center gap-3">
                    <div className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border bg-background text-foreground">
                        <TerminalIcon className="size-4" />
                    </div>
                    <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                            <SheetTitle className="truncate text-[15px] leading-5">{title}</SheetTitle>
                            <span
                                role="status"
                                className="inline-flex shrink-0 items-center gap-1.5 text-[11px] font-medium text-muted-foreground"
                            >
                                <span className={cn('size-1.5 rounded-full', state.dot)} />
                                {state.label}
                            </span>
                        </div>
                        <SheetDescription className="truncate font-mono text-xs">
                            {container
                                ? `${composeService ? `compose service ${composeService}` : `docker exec -it ${container.containerName}`} · ${target}`
                                : `Host shell · ${target}`}
                        </SheetDescription>
                    </div>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        onClick={onToggleExpanded}
                        aria-label={expanded ? 'Restore terminal' : 'Expand terminal'}
                        title={expanded ? 'Restore terminal' : 'Expand terminal'}
                        className="hidden sm:inline-flex"
                    >
                        {expanded ? <Minimize2 /> : <Maximize2 />}
                    </Button>
                    <Button type="button" variant="ghost" size="icon-sm" onClick={onClose} aria-label="Close terminal">
                        <X />
                    </Button>
                </div>
            </SheetHeader>

            <div className="flex flex-wrap items-center gap-2 border-b border-border px-4 py-2.5 sm:px-5">
                {swarmTasks.length > 0 && (
                    <SearchSelect
                        aria-label="Replica"
                        className="h-8 w-56 rounded-md border-border bg-transparent px-2.5 font-mono text-xs shadow-none hover:bg-muted/60 data-popup-open:bg-muted/60"
                        searchPlaceholder="Search replicas…"
                        value={taskId}
                        onValueChange={setTaskId}
                        searchable
                        options={swarmTasks.map((task) => ({ value: task.id, label: task.label }))}
                    />
                )}
                {composeServices.length > 0 && (
                    <SearchSelect
                        aria-label="Container"
                        className="h-8 w-44 rounded-md border-border bg-transparent px-2.5 font-mono text-xs shadow-none hover:bg-muted/60 data-popup-open:bg-muted/60"
                        searchPlaceholder="Search containers…"
                        value={composeService}
                        onValueChange={setComposeService}
                        searchable
                        options={composeServices.map((name) => ({
                            value: name,
                            label: name,
                            icon: (
                                <ServiceIcon
                                    key={name}
                                    service={{ kind: 'compose', name, image: container?.composeImages?.[name] }}
                                    className="size-4"
                                />
                            ),
                        }))}
                    />
                )}
                <SlidingGroup
                    role="group"
                    aria-label="Shell"
                    activeKey={shell}
                    pillClassName="rounded-[5px] bg-card shadow-[0_1px_1.5px_rgba(0,0,0,0.12)]"
                    className="inline-flex h-8 items-center rounded-md border border-border bg-muted/50 p-0.5 font-mono text-xs"
                >
                    {(['bash', 'sh'] as const).map((s) => (
                        <button
                            key={s}
                            type="button"
                            aria-pressed={shell === s}
                            data-active={shell === s}
                            onClick={() => setShell(s)}
                            className={cn(
                                'relative z-10 h-full cursor-pointer rounded-[5px] px-3 transition-colors duration-200 outline-none focus-visible:ring-2 focus-visible:ring-ring',
                                shell === s
                                    ? 'font-medium text-foreground'
                                    : 'text-muted-foreground hover:text-foreground',
                            )}
                        >
                            {s}
                        </button>
                    ))}
                </SlidingGroup>
                <div className="ml-auto flex items-center gap-0.5 text-muted-foreground">
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        onClick={() => {
                            termRef.current?.clear();
                            termRef.current?.focus();
                        }}
                        aria-label="Clear terminal"
                        title="Clear terminal"
                    >
                        <Eraser />
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        onClick={reconnect}
                        aria-label="Start a new session"
                        title="Start a new session"
                    >
                        <RotateCw />
                    </Button>
                </div>
            </div>

            {errorMsg && (
                <div role="alert" className="border-b border-danger-border bg-danger-bg px-5 py-2 text-xs text-danger">
                    {errorMsg}
                </div>
            )}

            {/* The padding sits outside the xterm mount node: FitAddon would count it as usable rows. */}
            <div className="min-h-0 flex-1 bg-background py-3 pr-2 pl-4 text-foreground">
                <div ref={containerRef} className="h-full w-full overflow-hidden" />
            </div>

            {ended && (
                <div className="flex items-center justify-between gap-3 border-t border-border bg-muted/30 px-5 py-2.5 text-xs text-muted-foreground">
                    <span>The shell is no longer attached.</span>
                    <Button type="button" size="xs" onClick={reconnect}>
                        <RotateCw />
                        Reconnect
                    </Button>
                </div>
            )}
        </>
    );
}
