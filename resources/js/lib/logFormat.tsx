import type { ReactNode } from 'react';
/* eslint-disable no-control-regex -- matching ANSI escape sequences is the point */

const ANSI = /\x1b\[([0-9;]*)m/g;
const ANSI_OTHER = /\x1b\[[0-9;?]*[A-Za-ln-z]|\x1b\][^\x07]*\x07/g;

const ANSI_COLORS: Record<number, string> = {
    30: 'text-muted-foreground',
    31: 'text-red-400',
    32: 'text-emerald-400',
    33: 'text-amber-400',
    34: 'text-blue-400',
    35: 'text-fuchsia-400',
    36: 'text-cyan-400',
    37: 'text-foreground',
    90: 'text-muted-foreground',
    91: 'text-red-400',
    92: 'text-emerald-400',
    93: 'text-amber-400',
    94: 'text-blue-400',
    95: 'text-fuchsia-400',
    96: 'text-cyan-400',
    97: 'text-foreground',
};

export type AnsiSpan = { text: string; className: string };

export function hasAnsi(text: string) {
    return text.includes('\x1b');
}

/** Splits text into spans styled from SGR codes; other escape sequences are dropped. */
export function parseAnsi(input: string): AnsiSpan[] {
    const text = input.replace(ANSI_OTHER, '');
    const spans: AnsiSpan[] = [];
    let color = '';
    let bold = false;
    let dim = false;
    let last = 0;
    const push = (end: number) => {
        if (end > last) {
            spans.push({
                text: text.slice(last, end),
                className: [color, bold && 'font-semibold', dim && 'opacity-60'].filter(Boolean).join(' '),
            });
        }
    };
    for (const m of text.matchAll(ANSI)) {
        push(m.index);
        last = m.index + m[0].length;
        for (const code of (m[1] || '0').split(';').map(Number)) {
            if (code === 0) {
                color = '';
                bold = false;
                dim = false;
            } else if (code === 1) bold = true;
            else if (code === 2) dim = true;
            else if (code === 22) bold = dim = false;
            else if (code === 39) color = '';
            else if (ANSI_COLORS[code]) color = ANSI_COLORS[code];
        }
    }
    push(text.length);
    return spans;
}

export function stripAnsi(text: string) {
    return text.replace(ANSI_OTHER, '').replace(ANSI, '');
}

export type JsonLine = { prefix: string; source: string; pretty: string };

/** Detects a JSON object/array at the end of a log line (optionally after a text prefix). */
export function parseJsonLine(text: string): JsonLine | null {
    const end = text.trimEnd();
    if (!/[}\]]$/.test(end)) return null;
    const start = end.search(/[{[]/);
    if (start < 0) return null;
    const source = end.slice(start);
    try {
        const value: unknown = JSON.parse(source);
        if (typeof value !== 'object' || value === null || Object.keys(value).length === 0) return null;
        return { prefix: end.slice(0, start), source, pretty: JSON.stringify(value, null, 2) };
    } catch {
        return null;
    }
}

const SKY = 'text-sky-600 dark:text-sky-400';
const METHODS = 'GET|POST|PUT|PATCH|DELETE|HEAD|OPTIONS';

/** One alternation per token kind; the named group that matched picks the style. */
const PLAIN_TOKEN = new RegExp(
    [
        String.raw`(?<url>https?:\/\/[^\s"'<>)\]]+)`,
        String.raw`(?<err>(?<![\w])(?:ERROR|FATAL|PANIC|ERR!|ERR_[A-Z_]+)(?![a-z])|\bnpm error\b|[✗✘❌])`,
        String.raw`(?<warn>(?<![\w])(?:WARN(?:ING)?)(?![a-z])|\bnpm warn\b|⚠️?)`,
        String.raw`(?<info>(?<![\w])(?:INFO|NOTICE)(?![a-z])|\bnpm notice\b)`,
        String.raw`(?<debug>(?<![\w])(?:DEBUG|TRACE)(?![a-z]))`,
        String.raw`(?<ok>[✓✔✅]|\b(?:Ready|DONE|PASS(?:ED)?|SUCCESS)\b)`,
        String.raw`(?<method>\b(?:${METHODS})\b(?=\s+[/\w]))`,
        String.raw`(?<status>(?<=\b(?:${METHODS})\s+\S+\s+(?:\S+\s+)?)[1-5]\d{2}\b|(?<=" )[1-5]\d{2}(?= ))`,
        String.raw`(?<dur>(?<![\w.])\d+(?:\.\d+)?(?:ms|µs|ns|s)\b)`,
        String.raw`(?<kv>\b[A-Za-z_][\w.-]*=(?:"[^"]*"|[^\s"]+))`,
    ].join('|'),
    'gu',
);

const PLAIN_PREFIX = /^(\s*)(>>>|==>|-----> |\$ |> |▲ |#\d+ |Step \d+\/\d+|\[\+\])/;

const statusClass = (code: string) =>
    code[0] === '2' ? 'text-success' : code[0] === '3' ? SKY : code[0] === '4' ? 'text-warning' : 'text-destructive';

function tokenClass(groups: Record<string, string | undefined>, text: string): string {
    if (groups.url) return SKY;
    if (groups.err) return 'font-semibold text-destructive';
    if (groups.warn) return 'font-semibold text-warning';
    if (groups.info) return `font-semibold ${SKY}`;
    if (groups.debug) return 'font-semibold text-muted-foreground';
    if (groups.ok) return 'text-success';
    if (groups.method) return 'font-semibold';
    if (groups.status) return `font-semibold ${statusClass(text)}`;
    return 'text-muted-foreground';
}

/** Colours the tokens of a plain (non-ANSI) line; ordinary words keep the default text colour. */
function renderPlain(text: string, mark: (part: string) => ReactNode): ReactNode {
    const parts: ReactNode[] = [];
    let rest = text;
    const prefix = PLAIN_PREFIX.exec(text);
    if (prefix) {
        parts.push(
            prefix[1],
            <span key="prefix" className="text-muted-foreground">
                {mark(prefix[2])}
            </span>,
        );
        rest = text.slice(prefix[0].length);
    }
    let last = 0;
    for (const m of rest.matchAll(PLAIN_TOKEN)) {
        if (m.index > last) parts.push(mark(rest.slice(last, m.index)));
        const [token] = m;
        if (m.groups?.kv) {
            const eq = token.indexOf('=');
            parts.push(
                <span key={m.index}>
                    <span className="text-muted-foreground">{mark(token.slice(0, eq + 1))}</span>
                    <span className="text-foreground/80">{mark(token.slice(eq + 1))}</span>
                </span>,
            );
        } else {
            parts.push(
                <span key={m.index} className={tokenClass(m.groups ?? {}, token)}>
                    {mark(token)}
                </span>,
            );
        }
        last = m.index + token.length;
    }
    if (last < rest.length) parts.push(mark(rest.slice(last)));
    return parts.map((p, i) => (typeof p === 'string' ? <span key={`t${i}`}>{p}</span> : p));
}

/** Renders a log message: ANSI colours when the process emitted them, token colouring otherwise. */
export function renderMessage(text: string, mark: (part: string) => ReactNode): ReactNode {
    if (!hasAnsi(text)) return renderPlain(text, mark);
    return parseAnsi(text).map((s, i) => (
        <span key={i} className={s.className}>
            {mark(s.text)}
        </span>
    ));
}
