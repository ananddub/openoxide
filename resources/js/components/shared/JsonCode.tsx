import { Fragment, type ReactNode } from 'react';
import { cn } from '../../lib/utils';

const TOKEN = /("(?:\\.|[^"\\])*")(\s*:)?|\b(true|false|null)\b|(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)/g;

/** Same palette as the Traefik/YAML editor (VS Code Light+ / Dark+). */
function highlight(line: string): ReactNode[] {
    const out: ReactNode[] = [];
    let last = 0;
    for (const m of line.matchAll(TOKEN)) {
        const at = m.index ?? 0;
        if (at > last) out.push(<span key={`p${at}`}>{line.slice(last, at)}</span>);
        let cls = 'text-[#098658] dark:text-[#b5cea8]';
        if (m[1] !== undefined) {
            cls = m[2] ? 'text-[#0451a5] dark:text-[#9cdcfe]' : 'text-[#a31515] dark:text-[#ce9178]';
        } else if (m[3] !== undefined) {
            cls = 'text-[#0000ff] dark:text-[#569cd6]';
        }
        out.push(
            <Fragment key={`t${at}`}>
                <span className={cls}>{m[1] ?? m[3] ?? m[4]}</span>
                {m[2] && <span className="text-[#6e7781] dark:text-[#808080]">{m[2]}</span>}
            </Fragment>,
        );
        last = at + m[0].length;
    }
    if (last < line.length) out.push(<span key="end">{line.slice(last)}</span>);
    return out;
}

/** Read-only, line-numbered, syntax-highlighted JSON. */
export function JsonCode({ value, className }: { value: string; className?: string }) {
    const lines = value.split('\n');
    return (
        <div
            className={cn('overflow-auto bg-white py-3 font-mono text-xs leading-[1.65] dark:bg-[#1e1e1e]', className)}
        >
            <table className="w-full border-collapse">
                <tbody>
                    {lines.map((line, i) => (
                        <tr key={i}>
                            <td className="w-10 min-w-10 pr-3 text-right align-top text-[#6e7781] select-none dark:text-[#6e7681]">
                                {i + 1}
                            </td>
                            <td className="pr-4 align-top break-words whitespace-pre-wrap text-[#383a42] dark:text-[#d4d4d4]">
                                {highlight(line)}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
