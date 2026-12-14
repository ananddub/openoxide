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

/** Renders a log message; only colours emitted by the process itself (ANSI) are applied. */
export function renderMessage(text: string, mark: (part: string) => ReactNode): ReactNode {
    if (!hasAnsi(text)) return mark(text);
    return parseAnsi(text).map((s, i) => (
        <span key={i} className={s.className}>
            {mark(s.text)}
        </span>
    ));
}
