import { useId, useLayoutEffect, useRef, useState } from 'react';
import { cn } from '../../lib/utils';
import { SlidingGroup } from '../ListKit';
import { STATUS_CLASSES, type Point, type Range } from './analyticsFormat';

const HEIGHT = 280;
const LEFT = 44;
const RIGHT = 12;
const TOP = 12;
const BOTTOM = 24;
const PLOT = HEIGHT - TOP - BOTTOM;

const compact = new Intl.NumberFormat('en', { notation: 'compact' });

const VIEWS = [
    { key: 'requests', label: 'Requests' },
    { key: 'status', label: 'By status' },
    { key: 'errors', label: 'Errors' },
] as const;
type View = (typeof VIEWS)[number]['key'];

const errorsOf = (point: Point) => point.status_4xx + point.status_5xx;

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

/** Monotone cubic path, so the curve never overshoots below zero or above a bucket's value. */
export function smoothPath(points: [number, number][]): string {
    if (points.length === 0) return '';
    if (points.length === 1) return `M${points[0][0]} ${points[0][1]}`;
    const n = points.length;
    const dx = points.slice(1).map((p, i) => p[0] - points[i][0]);
    const slope = points.slice(1).map((p, i) => (p[1] - points[i][1]) / dx[i]);
    const tangent = points.map((_, i) => {
        if (i === 0) return slope[0];
        if (i === n - 1) return slope[n - 2];
        return slope[i - 1] * slope[i] <= 0 ? 0 : (slope[i - 1] + slope[i]) / 2;
    });
    let d = `M${points[0][0]} ${points[0][1]}`;
    for (let i = 0; i < n - 1; i++) {
        const w = dx[i] / 3;
        d += `C${points[i][0] + w} ${points[i][1] + tangent[i] * w} ${points[i + 1][0] - w} ${points[i + 1][1] - tangent[i + 1] * w} ${points[i + 1][0]} ${points[i + 1][1]}`;
    }
    return d;
}

export function Sparkline({ values, className }: { values: number[]; className?: string }) {
    const gradient = useId();
    const w = 100;
    const h = 28;
    const peak = Math.max(1, ...values);
    const step = values.length > 1 ? w / (values.length - 1) : w;
    const pts: [number, number][] = values.map((v, i) => [i * step, h - 2 - (v / peak) * (h - 4)]);
    const line = smoothPath(pts);
    return (
        <svg
            viewBox={`0 0 ${w} ${h}`}
            preserveAspectRatio="none"
            aria-hidden
            className={cn('h-7 w-full overflow-visible', className)}
        >
            {pts.length > 1 && <path d={`${line}L${w} ${h}L0 ${h}Z`} fill={`url(#${gradient})`} />}
            <path d={line} fill="none" stroke="currentColor" strokeWidth="1.5" vectorEffect="non-scaling-stroke" />
        </svg>
    );
}

export function AnalyticsRequestsChart({
    series,
    range,
    empty = false,
}: {
    series: Point[];
    range: Range;
    empty?: boolean;
}) {
    const frame = useRef<HTMLDivElement>(null);
    const gradient = useId();
    const [width, setWidth] = useState(0);
    const [hover, setHover] = useState<number | null>(null);
    const [view, setView] = useState<View>('requests');
    const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());

    useLayoutEffect(() => {
        const element = frame.current;
        if (!element) return;
        const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
        observer.observe(element);
        return () => observer.disconnect();
    }, []);

    const visible = STATUS_CLASSES.filter((status) => !hidden.has(status.key));
    const value = (point: Point) =>
        view === 'errors'
            ? errorsOf(point)
            : view === 'status'
              ? visible.reduce((sum, status) => sum + point[status.key], 0)
              : point.requests;

    const peak = Math.max(0, ...series.map(value));
    const scale = ticks(peak);
    const max = scale[scale.length - 1];
    const inner = Math.max(0, width - LEFT - RIGHT);
    const slot = inner / Math.max(1, series.length);
    const y = (v: number) => TOP + PLOT - (v / max) * PLOT;
    const center = (index: number) => LEFT + slot * (index + 0.5);
    const bar = Math.max(1, Math.min(24, slot - 2));
    const labelEvery = Math.max(1, Math.ceil(series.length / Math.max(2, Math.floor(width / 90))));
    const point = hover === null ? undefined : series[hover];
    const total = series.reduce((sum, p) => sum + value(p), 0);
    const peakIndex = series.findIndex((p) => value(p) === peak);

    const areaPoints: [number, number][] = series.map((p, i) => [center(i), y(value(p))]);
    const line = smoothPath(areaPoints);
    const tone = view === 'errors' ? 'text-red-500' : 'text-blue-500 dark:text-blue-400';

    const toggle = (key: string) =>
        setHidden((current) => {
            const next = new Set(current);
            if (next.has(key)) next.delete(key);
            else if (next.size < STATUS_CLASSES.length - 1) next.add(key);
            return next;
        });

    return (
        <section className="min-w-0 rounded-xl border border-border bg-card p-4">
            <div className="flex flex-wrap items-start justify-between gap-3">
                <div>
                    <h4 className="text-sm font-medium text-foreground">Traffic over time</h4>
                    <p className="mt-0.5 text-[11px] text-muted-foreground tabular-nums">
                        {total.toLocaleString()} {view === 'errors' ? 'errors' : 'requests'} · peak{' '}
                        {peak.toLocaleString()} per bucket
                    </p>
                </div>
                <SlidingGroup
                    role="tablist"
                    aria-label="Chart view"
                    activeKey={view}
                    className="flex rounded-lg border border-border p-0.5"
                >
                    {VIEWS.map((option) => (
                        <button
                            key={option.key}
                            type="button"
                            role="tab"
                            aria-selected={view === option.key}
                            data-active={view === option.key}
                            onClick={() => setView(option.key)}
                            className={cn(
                                'relative z-10 cursor-pointer rounded-md px-2.5 py-1 text-xs font-medium transition-colors duration-200 outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
                                view === option.key ? 'text-foreground' : 'text-muted-foreground hover:text-foreground',
                            )}
                        >
                            {option.label}
                        </button>
                    ))}
                </SlidingGroup>
            </div>

            {view === 'status' && (
                <div className="mt-3 flex flex-wrap items-center gap-1.5 text-[11px]">
                    {STATUS_CLASSES.map((status) => {
                        const off = hidden.has(status.key);
                        return (
                            <button
                                key={status.key}
                                type="button"
                                aria-pressed={!off}
                                onClick={() => toggle(status.key)}
                                className={cn(
                                    'flex cursor-pointer items-center gap-1.5 rounded-full border border-border px-2 py-0.5 transition-opacity',
                                    off ? 'text-muted-foreground opacity-50' : 'text-foreground',
                                )}
                            >
                                <span className={cn('size-2 rounded-[2px]', status.color)} />
                                {status.label} · {status.name}
                            </button>
                        );
                    })}
                </div>
            )}

            <div
                ref={frame}
                className="relative mt-3 w-full min-w-0 overflow-hidden"
                style={{ height: HEIGHT }}
                onMouseLeave={() => setHover(null)}
            >
                {width > 0 && (
                    <svg
                        width={width}
                        height={HEIGHT}
                        role="img"
                        aria-label="Traffic over time. Use the arrow keys to read each point."
                        tabIndex={0}
                        className="block text-[11px] tabular-nums outline-none focus-visible:ring-2 focus-visible:ring-ring"
                        onMouseMove={(event) => {
                            const x = event.clientX - event.currentTarget.getBoundingClientRect().left - LEFT;
                            setHover(x < 0 || x > inner ? null : Math.min(series.length - 1, Math.floor(x / slot)));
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
                        {scale.map((tick) => (
                            <g key={tick}>
                                <line
                                    x1={LEFT}
                                    x2={width - RIGHT}
                                    y1={y(tick)}
                                    y2={y(tick)}
                                    className="stroke-border"
                                    strokeDasharray={tick ? '3 4' : undefined}
                                />
                                <text x={LEFT - 8} y={y(tick) + 4} textAnchor="end" className="fill-muted-foreground">
                                    {compact.format(tick)}
                                </text>
                            </g>
                        ))}

                        {view !== 'status' && series.length > 0 && (
                            <g className={tone}>
                                <defs>
                                    <linearGradient id={gradient} x1="0" x2="0" y1="0" y2="1">
                                        <stop offset="0" stopColor="currentColor" stopOpacity="0.28" />
                                        <stop offset="1" stopColor="currentColor" stopOpacity="0" />
                                    </linearGradient>
                                </defs>
                                <path
                                    d={`${line}L${center(series.length - 1)} ${y(0)}L${center(0)} ${y(0)}Z`}
                                    fill={`url(#${gradient})`}
                                />
                                <path
                                    d={line}
                                    fill="none"
                                    stroke="currentColor"
                                    strokeWidth="2"
                                    strokeLinejoin="round"
                                    strokeLinecap="round"
                                />
                            </g>
                        )}

                        {view === 'status' &&
                            series.map((item, index) => {
                                let base = 0;
                                const present = visible.filter((status) => item[status.key] > 0);
                                return present.map((status, order) => {
                                    const bottom = y(base);
                                    base += item[status.key];
                                    const top = y(base);
                                    const x = center(index) - bar / 2;
                                    const last = order === present.length - 1;
                                    const height = Math.max(1, bottom - top - (last ? 0 : 1));
                                    const radius = last ? Math.min(3, bar / 2, height) : 0;
                                    return (
                                        <path
                                            key={`${item.at}-${status.key}`}
                                            className={cn(
                                                status.fill,
                                                hover !== null && hover !== index && 'opacity-60',
                                            )}
                                            d={`M${x} ${bottom}v${radius - height}q0 ${-radius} ${radius} ${-radius}h${bar - 2 * radius}q${radius} 0 ${radius} ${radius}v${height - radius}z`}
                                        />
                                    );
                                });
                            })}

                        {hover !== null && point && (
                            <>
                                <line
                                    x1={center(hover)}
                                    x2={center(hover)}
                                    y1={TOP}
                                    y2={TOP + PLOT}
                                    className="stroke-muted-foreground"
                                    strokeDasharray="2 3"
                                />
                                {view !== 'status' && (
                                    <circle
                                        cx={center(hover)}
                                        cy={y(value(point))}
                                        r="4.5"
                                        strokeWidth="2"
                                        className={cn('fill-card stroke-current', tone)}
                                    />
                                )}
                            </>
                        )}

                        {view !== 'status' && peak > 0 && hover === null && peakIndex >= 0 && (
                            <g className={tone}>
                                <circle cx={center(peakIndex)} cy={y(peak)} r="3" fill="currentColor" />
                            </g>
                        )}

                        {series.map(
                            (item, index) =>
                                (series.length - 1 - index) % labelEvery === 0 && (
                                    <text
                                        key={item.at}
                                        x={Math.min(center(index), width - 20)}
                                        y={HEIGHT - 6}
                                        textAnchor="middle"
                                        className="fill-muted-foreground"
                                    >
                                        {axisTime(item.at, range)}
                                    </text>
                                ),
                        )}
                    </svg>
                )}

                {empty && (
                    <div className="pointer-events-none absolute inset-0 flex items-center justify-center pb-6">
                        <span className="rounded-full border border-border bg-popover px-3 py-1 text-xs text-muted-foreground shadow-sm">
                            No traffic in this range yet
                        </span>
                    </div>
                )}

                {point && hover !== null && (
                    <div
                        className="pointer-events-none absolute top-2 z-10 min-w-44 rounded-lg border border-border bg-popover px-3 py-2 text-xs text-popover-foreground shadow-lg"
                        style={
                            center(hover) > width / 2
                                ? { right: width - center(hover) + 14 }
                                : { left: center(hover) + 14 }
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
