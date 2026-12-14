import { FitAddon } from '@xterm/addon-fit';
import { type ITheme, Terminal } from '@xterm/xterm';
import '@xterm/xterm/css/xterm.css';
import { Eraser, Maximize2, Minimize2, RotateCw, Terminal as TerminalIcon, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button } from './ui/button';
import { SearchSelect } from './ui/search-select';
import { ServiceIcon } from './shared/ServiceIcon';
import { csrfToken } from '../lib/csrfToken';
import { cn } from '../lib/utils';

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
        pill: 'border-warning-border bg-warning-bg text-warning',
        dot: 'animate-pulse bg-warning-solid',
    },
    connected: {
        label: 'Connected',
        pill: 'border-success-border bg-success-bg text-success',
        dot: 'bg-success-solid',
    },
    closed: {
        label: 'Session closed',
        pill: 'border-neutral-border bg-neutral-bg text-neutral',
        dot: 'bg-neutral-solid',
    },
    error: {
        label: 'Failed',
        pill: 'border-danger-border bg-danger-bg text-danger',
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
    if (!server) return null;

    return (
        <TerminalModalDialog
            key={`${server.id}:${container?.id ?? 'host'}:${container?.composeService ?? ''}`}
            server={server}
            container={container ?? null}
            onClose={onClose}
        />
    );
}

function TerminalModalDialog({
    server,
    container,
    onClose,
}: {
    server: ServerTarget;
    container: ContainerTarget | null;
    onClose: () => void;
}) {
    const containerRef = useRef<HTMLDivElement | null>(null);
    const termRef = useRef<Terminal | null>(null);
    const [attempt, setAttempt] = useState(0);
    const [maximized, setMaximized] = useState(false);
    const [shell, setShell] = useState<'bash' | 'sh'>(container ? 'sh' : 'bash');
    const composeServices = container?.composeServices ?? [];
    const [composeService, setComposeService] = useState(container?.composeService ?? composeServices[0]);
    const [status, setStatus] = useState<'connecting' | 'connected' | 'closed' | 'error'>('connecting');
    const [errorMsg, setErrorMsg] = useState<string | null>(null);

    const serverId = server.id;
    const containerId = container?.id;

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
        term.open(containerRef.current);
        fit.fit();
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

        const resizeObserver = new ResizeObserver(() => fit.fit());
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
    }, [serverId, containerId, composeService, shell, attempt]);

    const state = STATUS[status];
    const ended = status === 'closed' || status === 'error';
    const reconnect = () => setAttempt((n) => n + 1);

    return (
        <div
            className={cn(
                'fixed inset-0 z-50 flex items-center justify-center bg-black/60 backdrop-blur-[2px]',
                maximized ? 'p-2' : 'p-3 sm:p-6',
            )}
            onMouseDown={(e) => {
                // mousedown, not click: a text selection dragged past the edge must not close the session.
                if (e.target === e.currentTarget) onClose();
            }}
        >
            <div
                role="dialog"
                aria-modal="true"
                aria-label={`Terminal for ${container ? container.name : server.name}`}
                className={cn(
                    'flex w-full flex-col overflow-hidden rounded-xl border border-border bg-card shadow-2xl',
                    maximized ? 'h-full' : 'h-[78vh] max-w-5xl',
                )}
            >
                <header className="flex items-center gap-3 border-b border-border px-3 py-2.5 sm:px-4">
                    <div className="flex size-8 shrink-0 items-center justify-center rounded-md border border-border bg-background text-foreground">
                        <TerminalIcon className="size-4" />
                    </div>
                    <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                            <h2 className="truncate text-sm font-semibold text-foreground">
                                {container ? `${container.name} · Container` : server.name}
                            </h2>
                            <span
                                role="status"
                                className={cn(
                                    'inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2 py-0.5 text-[11px] font-medium',
                                    state.pill,
                                )}
                            >
                                <span className={cn('size-1.5 rounded-full', state.dot)} />
                                {state.label}
                            </span>
                        </div>
                        <p className="truncate font-mono text-xs text-muted-foreground">
                            {container
                                ? `${composeService ? `compose service ${composeService}` : `docker exec -it ${container.containerName}`} · ${server.username}@${server.host}:${server.port}`
                                : `${server.username}@${server.host}:${server.port}`}
                        </p>
                    </div>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        onClick={onClose}
                        aria-label="Close terminal"
                        title="Close"
                    >
                        <X />
                    </Button>
                </header>

                <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border px-3 py-1.5 sm:px-4">
                    {composeServices.length > 0 && (
                        <SearchSelect
                            aria-label="Container"
                            className="h-7 w-48 font-mono"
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
                    <div
                        role="group"
                        aria-label="Shell"
                        className="inline-flex rounded-md bg-muted p-0.5 font-mono text-xs"
                    >
                        {(['bash', 'sh'] as const).map((s) => (
                            <button
                                key={s}
                                type="button"
                                aria-pressed={shell === s}
                                onClick={() => setShell(s)}
                                className={cn(
                                    'cursor-pointer rounded px-3 py-0.5 transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring',
                                    shell === s
                                        ? 'bg-card font-medium text-foreground shadow-sm'
                                        : 'text-muted-foreground hover:text-foreground',
                                )}
                            >
                                {s}
                            </button>
                        ))}
                    </div>
                    <div className="ml-auto flex items-center gap-1 text-muted-foreground">
                        <Button type="button" variant="ghost" size="xs" onClick={reconnect} title="Start a new session">
                            <RotateCw />
                            Reconnect
                        </Button>
                        <Button
                            type="button"
                            variant="ghost"
                            size="xs"
                            onClick={() => {
                                termRef.current?.clear();
                                termRef.current?.focus();
                            }}
                        >
                            <Eraser />
                            Clear
                        </Button>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon-xs"
                            onClick={() => {
                                setMaximized((m) => !m);
                                termRef.current?.focus();
                            }}
                            aria-label={maximized ? 'Restore size' : 'Maximize'}
                            title={maximized ? 'Restore size' : 'Maximize'}
                        >
                            {maximized ? <Minimize2 /> : <Maximize2 />}
                        </Button>
                    </div>
                </div>

                {errorMsg && (
                    <div
                        role="alert"
                        className="border-b border-danger-border bg-danger-bg px-4 py-2 text-xs text-danger"
                    >
                        {errorMsg}
                    </div>
                )}

                {/* The padding sits outside the xterm mount node: FitAddon would count it as usable rows. */}
                <div className="min-h-0 flex-1 bg-background py-2 pr-1 pl-3 text-foreground">
                    <div ref={containerRef} className="h-full w-full overflow-hidden" />
                </div>

                {ended && (
                    <footer className="flex items-center justify-between gap-3 border-t border-border px-4 py-2 text-xs text-muted-foreground">
                        <span>The shell is no longer attached.</span>
                        <Button type="button" size="xs" onClick={reconnect}>
                            Reconnect
                        </Button>
                    </footer>
                )}
            </div>
        </div>
    );
}
