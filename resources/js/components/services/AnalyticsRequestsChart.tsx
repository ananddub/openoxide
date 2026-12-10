import { useLayoutEffect, useRef, useState } from 'react';
import { cn } from '../../lib/utils';
import { STATUS_CLASSES, type Point, type Range } from './analyticsFormat';

const HEIGHT = 240;
const LEFT = 44;
const TOP = 8;
const BOTTOM = 22;
const PLOT = HEIGHT - TOP - BOTTOM;

const compact = new Intl.NumberFormat('en', { notation: 'compact' });

function axisTime(at: number, range: Range): string {
    const date = new Date(at * 1000);
    if (range === '1h' || range === '24h') return date.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    return date.toLocaleDateString([], { month: 'short', day: 'numeric' });
}

function bucketTime(at: number, range: Range): string {
    return new Date(at * 1000).toLocaleString([], {
        month: 'short',
        day: 'numeric',
        ...(range !== '30d' && { hour: '2-digit', minute: '2-digit' }),
    });
}

/** Four even gridline steps of 1, 2, 2.5 or 5 × 10ⁿ whole requests. */
function ticks(peak: number): number[] {
    const raw = Math.max(1, peak / 4);
    const magnitude = 10 ** Math.floor(Math.log10(raw));
    const factor = [1, 2, 2.5, 5, 10].find((f) => f * magnitude >= raw && Number.isInteger(f * magnitude)) ?? 10;
    return [0, 1, 2, 3, 4].map((index) => index * factor * magnitude);
}

export function AnalyticsRequestsChart({ series, range }: { series: Point[]; range: Range }) {
    const frame = useRef<HTMLDivElement>(null);
    const [width, setWidth] = useState(0);
    const [hover, setHover] = useState<number | null>(null);

    useLayoutEffect(() => {
        const element = frame.current;
        if (!element) return;
        const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
        observer.observe(element);
        return () => observer.disconnect();
    }, []);

    const scale = ticks(Math.max(0, ...series.map((point) => point.requests)));
    const max = scale[scale.length - 1];
    const slot = Math.max(0, width - LEFT) / Math.max(1, series.length);
    const bar = Math.max(1, Math.min(24, slot - 2));
    const y = (value: number) => TOP + PLOT - (value / max) * PLOT;
    const center = (index: number) => LEFT + slot * (index + 0.5);
    const labelEvery = Math.max(1, Math.ceil(series.length / Math.max(2, Math.floor(width / 100))));
    const point = hover === null ? undefined : series[hover];

    return (
        <section className="rounded-xl border border-border bg-card p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
                <h4 className="text-sm font-medium text-foreground">Requests over time</h4>
                <div className="flex items-center gap-3 text-[11px] text-muted-foreground">
                    {STATUS_CLASSES.map((status) => (
                        <span key={status.key} className="flex items-center gap-1.5">
                            <span className={cn('size-2 rounded-[2px]', status.color)} />
                            {status.label}
                        </span>
                    ))}
                </div>
            </div>
            <div ref={frame} className="relative mt-3" style={{ height: HEIGHT }} onMouseLeave={() => setHover(null)}>
                {width > 0 && (
                    <svg
                        width={width}
                        height={HEIGHT}
                        role="img"
                        aria-label="Requests over time by status class. Use the arrow keys to read each point."
                        tabIndex={0}
                        className="block text-[11px] tabular-nums outline-none focus-visible:ring-2 focus-visible:ring-ring"
                        onMouseMove={(event) => {
                            const x = event.clientX - event.currentTarget.getBoundingClientRect().left - LEFT;
                            setHover(x < 0 ? null : Math.min(series.length - 1, Math.floor(x / slot)));
                        }}
                        onKeyDown={(event) => {
                            const step = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
                            if (!step) return;
                            event.preventDefault();
                            setHover((index) =>
                                Math.max(0, Math.min(series.length - 1, (index ?? series.length) + step)),
                            );
                        }}
                        onBlur={() => setHover(null)}
                    >
                        {scale.map((value) => (
                            <g key={value}>
                                <line
                                    x1={LEFT}
                                    x2={width}
                                    y1={y(value)}
                                    y2={y(value)}
                                    className="stroke-border"
                                    strokeDasharray={value ? '3 4' : undefined}
                                />
                                <text x={LEFT - 8} y={y(value) + 4} textAnchor="end" className="fill-muted-foreground">
                                    {compact.format(value)}
                                </text>
                            </g>
                        ))}
                        {hover !== null && (
                            <>
                                <rect
                                    x={LEFT + slot * hover}
                                    y={TOP}
                                    width={slot}
                                    height={PLOT}
                                    className="fill-muted"
                                />
                                <line
                                    x1={center(hover)}
                                    x2={center(hover)}
                                    y1={TOP}
                                    y2={TOP + PLOT}
                                    className="stroke-muted-foreground"
                                    strokeDasharray="2 3"
                                />
                            </>
                        )}
                        {series.map((item, index) => {
                            let base = 0;
                            const present = STATUS_CLASSES.filter((status) => item[status.key] > 0);
                            return present.map((status, order) => {
                                const bottom = y(base);
                                base += item[status.key];
                                const top = y(base);
                                const x = center(index) - bar / 2;
                                const last = order === present.length - 1;
                                // A 1px surface gap separates stacked segments.
                                const height = Math.max(1, bottom - top - (last ? 0 : 1));
                                const radius = last ? Math.min(3, bar / 2, height) : 0;
                                return (
                                    <path
                                        key={`${item.at}-${status.key}`}
                                        className={status.fill}
                                        d={`M${x} ${bottom}v${radius - height}q0 ${-radius} ${radius} ${-radius}h${bar - 2 * radius}q${radius} 0 ${radius} ${radius}v${height - radius}z`}
                                    />
                                );
                            });
                        })}
                        {series.map(
                            (item, index) =>
                                // Counted from the newest point, which is the one always labelled.
                                (series.length - 1 - index) % labelEvery === 0 && (
                                    <text
                                        key={item.at}
                                        x={Math.min(center(index), width - 20)}
                                        y={HEIGHT - 4}
                                        textAnchor="middle"
                                        className="fill-muted-foreground"
                                    >
                                        {axisTime(item.at, range)}
                                    </text>
                                ),
                        )}
                    </svg>
                )}
                {point && hover !== null && (
                    <div
                        className="pointer-events-none absolute top-2 z-10 min-w-40 rounded-lg border border-border bg-popover px-3 py-2 text-xs text-popover-foreground shadow-lg"
                        style={
                            center(hover) > width / 2
                                ? { right: width - center(hover) + 12 }
                                : { left: center(hover) + 12 }
                        }
                    >
                        <div className="font-medium">{bucketTime(point.at, range)}</div>
                        <dl className="mt-1.5 grid grid-cols-[1fr_auto] gap-x-4 gap-y-1 tabular-nums">
                            {STATUS_CLASSES.map((status) => (
                                <div key={status.key} className="contents">
                                    <dt className="flex items-center gap-1.5 text-muted-foreground">
                                        <span className={cn('size-2 rounded-[2px]', status.color)} />
                                        {status.label}
                                    </dt>
                                    <dd className="text-right">{point[status.key].toLocaleString()}</dd>
                                </div>
                            ))}
                            <dt className="border-t border-border pt-1 font-medium">Total</dt>
                            <dd className="border-t border-border pt-1 text-right font-medium">
                                {point.requests.toLocaleString()}
                            </dd>
                        </dl>
                    </div>
                )}
            </div>
        </section>
    );
}
