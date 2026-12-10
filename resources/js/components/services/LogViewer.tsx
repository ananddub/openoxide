import { ArrowDownToLine, Check, Copy, Search, WrapText } from 'lucide-react';
import { type ReactNode, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import { copyText } from '../../lib/clipboard';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { Button } from '../ui/button';

const TIME_PATTERN = /^\[?(?:\d{4}-\d{2}-\d{2}[T ])?\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?\]?\s+/;
const LEVEL_PATTERN = /^\[?(error|fatal|warn(?:ing)?|debug)\b/i;
const SURFACE = 'bg-muted-solid dark:bg-sidebar';

function parseLine(line: string, index: number) {
    const time = TIME_PATTERN.exec(line)?.[0] ?? '';
    const text = line.slice(time.length);
    const level = LEVEL_PATTERN.exec(text)?.[1].toLowerCase() ?? '';
    return { number: index + 1, line, time, text, level };
}

function levelClass(level: string) {
    if (level === 'error' || level === 'fatal') return { row: 'bg-danger-bg', text: 'text-danger' };
    if (level.startsWith('warn')) return { row: 'bg-warning-bg', text: 'text-warning' };
    if (level === 'debug') return { row: '', text: 'text-muted-foreground' };
    return { row: '', text: '' };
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

const plural = (count: number, word: string, many = `${word}s`) => `${count} ${count === 1 ? word : many}`;

/** Terminal-style viewer for log output. */
export function LogViewer({
    logs,
    live = false,
    emptyText,
    lineClassName,
    actions,
    className,
    bodyClassName,
}: {
    logs: string | null | undefined;
    live?: boolean;
    emptyText: ReactNode;
    lineClassName?: (line: string) => string;
    actions?: ReactNode;
    className?: string;
    bodyClassName?: string;
}) {
    const [query, setQuery] = useState('');
    const [wrap, setWrap] = useState(true);
    const [follow, setFollow] = useState(true);
    const [copied, setCopied] = useState(false);
    const searchRef = useRef<HTMLInputElement>(null);
    const bodyRef = useRef<HTMLDivElement>(null);

    const raw = (logs ?? '').trimEnd();
    const lines = useMemo(() => (raw ? raw.split(/\r?\n/).map(parseLine) : []), [raw]);
    const needle = query.trim();
    const visible = needle ? lines.filter((l) => l.line.toLowerCase().includes(needle.toLowerCase())) : lines;
    const gutter = `${String(lines.length).length + 1}ch`;

    useLayoutEffect(() => {
        const body = bodyRef.current;
        if (follow && body) body.scrollTop = body.scrollHeight;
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

    const copyLogs = async () => {
        if (!logs || !(await copyText(logs))) return;
        setCopied(true);
        toast.success('Logs copied to clipboard');
        setTimeout(() => setCopied(false), 1500);
    };

    return (
        <div className={cn('flex min-h-0 flex-col', className)}>
            <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-border px-5 py-2.5">
                <span className="flex items-center gap-2 text-xs text-muted-foreground tabular-nums">
                    {live && <span className="size-1.5 animate-pulse rounded-full bg-warning-solid" />}
                    {needle ? `${visible.length} of ${plural(lines.length, 'line')}` : plural(lines.length, 'line')}
                </span>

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
                    <kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 rounded border border-border px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground">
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
                    SURFACE,
                    bodyClassName,
                )}
            >
                {visible.length > 0 ? (
                    <div className={cn(!wrap && 'w-max min-w-full')}>
                        {visible.map((l) => {
                            const style = levelClass(l.level);
                            return (
                                <div key={l.number} className={cn('flex hover:bg-muted', style.row)}>
                                    <span
                                        style={{ minWidth: `calc(${gutter} + 1.5rem)` }}
                                        className={cn(
                                            'sticky left-0 shrink-0 border-r border-border pr-3 text-right text-muted-foreground/60 select-none',
                                            SURFACE,
                                        )}
                                    >
                                        {l.number}
                                    </span>
                                    <span
                                        className={cn(
                                            'min-w-0 flex-1 px-3',
                                            wrap ? 'break-all whitespace-pre-wrap' : 'whitespace-pre',
                                            lineClassName?.(l.line) || style.text,
                                        )}
                                    >
                                        {l.time && (
                                            <span className="text-muted-foreground">{highlight(l.time, needle)}</span>
                                        )}
                                        {highlight(l.text, needle) || ' '}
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
