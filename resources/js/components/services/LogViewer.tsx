import { ArrowDownToLine, Check, ChevronRight, Copy, Download, Search, WrapText } from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { copyText } from '../../lib/clipboard';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { hasAnsi, parseJsonLine, renderMessage, stripAnsi } from '../../lib/logFormat';
import { Button } from '../ui/button';

const TIME_PATTERN =
    /^\[?(?:[A-Z][a-z]{2} [ \d]\d )?(?:\d{4}-\d{2}-\d{2}[T ])?\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?\]?\s+/;
export const LOG_SURFACE = 'bg-muted-solid dark:bg-sidebar';

type Level = 'trace' | 'debug' | 'info' | 'warn' | 'error';

const PINO_LEVELS: Record<number, Level> = {
    10: 'trace',
    20: 'debug',
    30: 'info',
    40: 'warn',
    50: 'error',
    60: 'error',
};
const LEVEL_NAMES: Record<string, Level> = {
    trace: 'trace',
    verbose: 'trace',
    debug: 'debug',
    info: 'info',
    information: 'info',
    notice: 'info',
    warn: 'warn',
    warning: 'warn',
    error: 'error',
    err: 'error',
    fatal: 'error',
    critical: 'error',
    panic: 'error',
};

const LEVEL_STYLE: Record<Level, { label: string; badge: string; row: string }> = {
    trace: { label: 'TRC', badge: 'text-muted-foreground', row: '' },
    debug: { label: 'DBG', badge: 'text-muted-foreground', row: '' },
    info: { label: 'INF', badge: 'text-sky-600 dark:text-sky-400', row: '' },
    warn: {
        label: 'WRN',
        badge: 'text-warning',
        row: 'bg-warning-bg shadow-[inset_2px_0_0_var(--warning-solid)]',
    },
    error: {
        label: 'ERR',
        badge: 'text-destructive',
        row: 'bg-destructive/6 shadow-[inset_2px_0_0_var(--destructive)]',
    },
};

const TEXT_ERROR = /\b(error|fatal|panic|exception|failed|failure|denied)\b|\bERR!/i;
const TEXT_WARN = /\b(warn|warning|deprecated)\b/i;
const TEXT_STEP = /^\s*(==>|#\d+\s|Step \d+\/\d+|\[\+\]|>>>|-----> )/;

const TIME_KEYS = ['time', 'timestamp', 'ts', '@timestamp', 'datetime', 't'];
const LEVEL_KEYS = ['level', 'severity', 'lvl', 'levelname'];
const MESSAGE_KEYS = ['msg', 'message', 'event', 'text'];
/** Process noise that every line repeats; still visible when the line is expanded. */
const HIDDEN_KEYS = new Set(['pid', 'hostname', 'v', 'name']);

type Structured = {
    time: string;
    level: Level | null;
    message: string;
    fields: [string, string][];
    value: unknown;
};

const isRecord = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);

function formatTime(value: unknown): string {
    const date = typeof value === 'number' ? new Date(value < 1e11 ? value * 1000 : value) : new Date(String(value));
    if (Number.isNaN(date.getTime())) return '';
    const pad = (n: number, w = 2) => String(n).padStart(w, '0');
    return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}.${pad(date.getMilliseconds(), 3)}`;
}

function formatValue(value: unknown): string {
    if (typeof value === 'string') return /[\s"=]/.test(value) || value === '' ? JSON.stringify(value) : value;
    return JSON.stringify(value);
}

/** Flattens nested objects one level deep to `a.b=c` pairs. */
function flatten(record: Record<string, unknown>, prefix = ''): [string, string][] {
    return Object.entries(record).flatMap(([key, value]): [string, string][] =>
        isRecord(value) && !prefix && Object.keys(value).length > 0
            ? flatten(value, `${key}.`)
            : [[prefix + key, formatValue(value)]],
    );
}

function interpret(value: unknown): Structured | null {
    if (!isRecord(value)) return null;
    const take = (keys: string[]) => keys.find((k) => k in value);
    const timeKey = take(TIME_KEYS);
    const levelKey = take(LEVEL_KEYS);
    const messageKey = take(MESSAGE_KEYS);
    const rawLevel = levelKey === undefined ? undefined : value[levelKey];
    const level =
        typeof rawLevel === 'number'
            ? (PINO_LEVELS[rawLevel] ?? null)
            : typeof rawLevel === 'string'
              ? (LEVEL_NAMES[rawLevel.toLowerCase()] ?? null)
              : null;
    const time = timeKey === undefined ? '' : formatTime(value[timeKey]);
    const used = new Set([timeKey, levelKey, messageKey].filter((k): k is string => k !== undefined));
    let message = messageKey !== undefined && typeof value[messageKey] === 'string' ? value[messageKey] : '';

    // Request logs often carry no message: lead with "POST /path" instead.
    const req = isRecord(value.req) ? value.req : isRecord(value.request) ? value.request : null;
    if (!message && req && typeof req.method === 'string' && typeof req.url === 'string') {
        message = `${req.method} ${req.url}`;
        used.add(req === value.req ? 'req' : 'request');
    }

    const rest = Object.fromEntries(Object.entries(value).filter(([k]) => !used.has(k) && !HIDDEN_KEYS.has(k)));
    if (!message && !level && !time && Object.keys(rest).length === 0) return null;
    return { time, level, message, fields: flatten(rest), value };
}

function parseLine(line: string, index: number) {
    const time = TIME_PATTERN.exec(line)?.[0] ?? '';
    const text = line.slice(time.length);
    const json = hasAnsi(text) ? null : parseJsonLine(text);
    const structured = json ? interpret(JSON.parse(json.source)) : null;
    const plain = stripAnsi(text);
    const level: Level | null = structured
        ? structured.level
        : TEXT_ERROR.test(plain)
          ? 'error'
          : TEXT_WARN.test(plain)
            ? 'warn'
            : null;
    return {
        number: index + 1,
        line,
        time,
        text,
        json,
        structured,
        level,
        step: !structured && TEXT_STEP.test(plain),
    };
}

type ParsedLine = ReturnType<typeof parseLine>;

/** Parses `raw`, reusing the lines of `previous` when `raw` only grew, so a tick costs only the new lines. */
function parseIncrementally(raw: string, previous: { raw: string; lines: ParsedLine[] }): ParsedLine[] {
    if (!raw) return [];
    if (!previous.raw || !raw.startsWith(previous.raw)) return raw.split(/\r?\n/).map(parseLine);
    // The last old line may have been cut short, so it is parsed again with the new text.
    const kept = previous.lines.slice(0, -1);
    const tail = raw.slice(previous.raw.lastIndexOf('\n') + 1).split(/\r?\n/);
    return kept.concat(tail.map((line, i) => parseLine(line, kept.length + i)));
}

function highlight(text: string, query: string): ReactNode {
    if (!query) return text;
    const escaped = query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return text.split(new RegExp(`(${escaped})`, 'gi')).map((part, i) =>
        i % 2 === 1 ? (
            <mark key={i} className="rounded-xs bg-warning-solid/35 text-inherit">
                {part}
            </mark>
        ) : (
            part
        ),
    );
}

const JSON_TOKEN = /("(?:\\.|[^"\\])*")(\s*:)?|\b(true|false|null)\b|-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/g;

function JsonTree({ text, query }: { text: string; query: string }) {
    const parts: ReactNode[] = [];
    let last = 0;
    for (const m of text.matchAll(JSON_TOKEN)) {
        if (m.index > last) parts.push(text.slice(last, m.index));
        const cls = m[2]
            ? 'text-foreground font-medium'
            : m[1]
              ? 'text-success'
              : m[3]
                ? 'text-warning'
                : 'text-sky-600 dark:text-sky-400';
        parts.push(
            <span key={m.index} className={cls}>
                {highlight(m[1] ? m[1] + (m[2] ?? '') : m[0], query)}
            </span>,
        );
        last = m.index + m[0].length;
    }
    parts.push(text.slice(last));
    return <>{parts}</>;
}

const plural = (count: number, word: string, many = `${word}s`) => `${count} ${count === 1 ? word : many}`;

/** Terminal-style viewer for log output. */
export function LogViewer({
    logs,
    live = false,
    emptyText,
    lineClassName,
    filter,
    actions,
    className,
    bodyClassName,
}: {
    logs: string | null | undefined;
    live?: boolean;
    emptyText: ReactNode;
    lineClassName?: (line: string) => string;
    /** Narrows which output `logs` holds; shown beside the line count. */
    filter?: ReactNode;
    actions?: ReactNode;
    className?: string;
    bodyClassName?: string;
}) {
    const [query, setQuery] = useState('');
    const [wrap, setWrap] = useState(true);
    const [follow, setFollow] = useState(true);
    const [copied, setCopied] = useState(false);
    const [expanded, setExpanded] = useState<ReadonlySet<number>>(new Set());
    const searchRef = useRef<HTMLInputElement>(null);
    const bodyRef = useRef<HTMLDivElement>(null);

    const raw = (logs ?? '').trimEnd();
    const parsed = useRef<{ raw: string; lines: ParsedLine[] }>({
        raw: '',
        lines: [],
    });
    const lines = useMemo(() => {
        const next = { raw, lines: parseIncrementally(raw, parsed.current) };
        parsed.current = next;
        return next.lines;
    }, [raw]);
    const needle = query.trim();
    const visible = needle
        ? lines.filter((l) => stripAnsi(l.line).toLowerCase().includes(needle.toLowerCase()))
        : lines;
    const gutter = `${String(lines.length).length + 1}ch`;

    useEffect(() => {
        if (!follow) return;
        // One scroll per frame however many chunks arrived in it.
        const frame = requestAnimationFrame(() => {
            const body = bodyRef.current;
            if (body) body.scrollTop = body.scrollHeight;
        });
        return () => cancelAnimationFrame(frame);
    }, [follow, lines, wrap, needle]);

    useEffect(() => {
        const onKey = (e: KeyboardEvent) => {
            if (e.defaultPrevented || !(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== 'f') return;
            const search = searchRef.current;
            if (!search?.getClientRects().length) return;
            const dialog = document.activeElement?.closest('[role="dialog"]');
            if (dialog && !dialog.contains(search)) return;
            e.preventDefault();
            search.focus();
            search.select();
        };
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, []);

    const toggleJson = (number: number) =>
        setExpanded((prev) => {
            const next = new Set(prev);
            if (!next.delete(number)) next.add(number);
            return next;
        });

    const copyLogs = async () => {
        if (!logs || !(await copyText(stripAnsi(logs)))) return;
        setCopied(true);
        toast.success('Logs copied to clipboard');
        setTimeout(() => setCopied(false), 1500);
    };

    const downloadLogs = () => {
        if (!logs) return;
        const url = URL.createObjectURL(new Blob([stripAnsi(logs)], { type: 'text/plain' }));
        const link = document.createElement('a');
        link.href = url;
        link.download = `logs-${new Date().toISOString().replace(/[:.]/g, '-')}.log`;
        link.click();
        URL.revokeObjectURL(url);
    };

    return (
        <div className={cn('relative flex min-h-0 flex-col', className)}>
            {live && (
                <div
                    aria-hidden
                    className="log-live-track pointer-events-none absolute inset-x-0 bottom-0 z-10 h-[2.5px] overflow-hidden"
                >
                    <span className="log-live-bar absolute inset-y-0 left-0 w-2/5" />
                </div>
            )}
            <div className="relative flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-border px-5 py-2.5">
                <span className="flex items-center gap-2 text-xs text-muted-foreground tabular-nums">
                    {needle ? `${visible.length} of ${plural(lines.length, 'line')}` : plural(lines.length, 'line')}
                </span>

                {filter}

                <div className="relative ml-auto min-w-40 flex-1 sm:max-w-64">
                    <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <input
                        ref={searchRef}
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        onKeyDown={(e) => {
                            if (e.key !== 'Escape' || !query) return;
                            e.stopPropagation();
                            setQuery('');
                        }}
                        aria-label="Find in logs"
                        placeholder="Find in logs"
                        className="h-8 w-full rounded-md border border-border bg-transparent pr-14 pl-8 text-[13px] text-foreground outline-none placeholder:text-muted-foreground focus:border-ring"
                    />
                    <kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 font-mono text-[11px] text-muted-foreground select-none">
                        Ctrl+F
                    </kbd>
                </div>

                <div className="flex items-center gap-1 text-muted-foreground">
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Wrap lines"
                        title="Wrap lines"
                        aria-pressed={wrap}
                        className="aria-pressed:bg-muted aria-pressed:text-foreground"
                        onClick={() => setWrap((w) => !w)}
                    >
                        <WrapText className="size-3.5" />
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Follow output"
                        title="Scroll to bottom and follow"
                        aria-pressed={follow}
                        className="aria-pressed:bg-muted aria-pressed:text-foreground"
                        onClick={() => setFollow((f) => !f)}
                    >
                        <ArrowDownToLine className="size-3.5" />
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Copy logs"
                        title="Copy logs"
                        disabled={!raw}
                        onClick={() => void copyLogs()}
                    >
                        {copied ? <Check className="size-3.5 text-success" /> : <Copy className="size-3.5" />}
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label="Download logs"
                        title="Download logs"
                        disabled={!raw}
                        onClick={downloadLogs}
                    >
                        <Download className="size-3.5" />
                    </Button>
                    {actions}
                </div>
            </div>

            <div
                ref={bodyRef}
                onScroll={(e) => {
                    const body = e.currentTarget;
                    setFollow(body.scrollHeight - body.scrollTop - body.clientHeight <= 8);
                }}
                className={cn(
                    'min-h-0 flex-1 overflow-auto py-2 font-mono text-xs leading-5 text-foreground',
                    LOG_SURFACE,
                    bodyClassName,
                )}
            >
                {visible.length > 0 ? (
                    <div className={cn(!wrap && 'w-max min-w-full')}>
                        {visible.map((l) => {
                            const st = l.structured;
                            const open = expanded.has(l.number);
                            const mark = (part: string) => highlight(part, needle);
                            return (
                                <div
                                    key={l.number}
                                    className={cn(
                                        'flex hover:bg-muted',
                                        l.level && LEVEL_STYLE[l.level].row,
                                        l.step && 'mt-1 font-medium text-foreground',
                                    )}
                                >
                                    <span
                                        style={{ minWidth: `calc(${gutter} + 1.5rem)` }}
                                        className={cn(
                                            'sticky left-0 shrink-0 border-r border-border pr-3 text-right text-muted-foreground/70 select-none',
                                            LOG_SURFACE,
                                        )}
                                    >
                                        {l.number}
                                    </span>
                                    <span
                                        className={cn(
                                            'min-w-0 flex-1 px-3',
                                            wrap ? 'break-words whitespace-pre-wrap' : 'whitespace-pre',
                                            lineClassName?.(l.line),
                                            l.json && 'cursor-pointer',
                                        )}
                                        onClick={
                                            l.json
                                                ? () => {
                                                      if (window.getSelection()?.isCollapsed ?? true)
                                                          toggleJson(l.number);
                                                  }
                                                : undefined
                                        }
                                    >
                                        {l.json && (
                                            <ChevronRight
                                                aria-hidden
                                                className={cn(
                                                    'mr-1 -ml-1 inline size-3 align-[-2px] text-muted-foreground transition-transform select-none',
                                                    open && 'rotate-90',
                                                )}
                                            />
                                        )}
                                        {(st?.time || l.time) && (
                                            <span className="mr-2 text-muted-foreground tabular-nums">
                                                {mark((st?.time || l.time).trimEnd())}
                                            </span>
                                        )}
                                        {st ? (
                                            <>
                                                {l.level && (
                                                    <span
                                                        className={cn(
                                                            'mr-2 font-semibold select-none',
                                                            LEVEL_STYLE[l.level].badge,
                                                        )}
                                                    >
                                                        {LEVEL_STYLE[l.level].label}
                                                    </span>
                                                )}
                                                {l.json?.prefix.trim() && (
                                                    <span className="mr-2 text-muted-foreground">
                                                        {mark(l.json.prefix.trim())}
                                                    </span>
                                                )}
                                                {st.message && (
                                                    <span className="mr-2 font-medium text-foreground">
                                                        {mark(st.message)}
                                                    </span>
                                                )}
                                                {!open &&
                                                    st.fields.map(([key, value]) => (
                                                        <span key={key} className="mr-2 inline-block">
                                                            <span className="text-muted-foreground">{mark(key)}=</span>
                                                            <span className="text-foreground/80">{mark(value)}</span>
                                                        </span>
                                                    ))}
                                                {open && (
                                                    <span className="mt-1 mb-1 block rounded-md border border-border bg-background/60 px-3 py-2 whitespace-pre-wrap">
                                                        <JsonTree
                                                            text={JSON.stringify(st.value, null, 2)}
                                                            query={needle}
                                                        />
                                                    </span>
                                                )}
                                            </>
                                        ) : l.json ? (
                                            <>
                                                {renderMessage(l.json.prefix, mark)}
                                                {open ? (
                                                    <span className="mt-1 mb-1 block rounded-md border border-border bg-background/60 px-3 py-2 whitespace-pre-wrap">
                                                        <JsonTree text={l.json.pretty} query={needle} />
                                                    </span>
                                                ) : (
                                                    mark(l.json.source)
                                                )}
                                            </>
                                        ) : (
                                            renderMessage(l.text, mark) || ' '
                                        )}
                                    </span>
                                </div>
                            );
                        })}
                    </div>
                ) : (
                    <div className="px-5 py-2 text-muted-foreground">
                        {needle ? `No log line matches "${needle}".` : emptyText}
                    </div>
                )}
            </div>
        </div>
    );
}
