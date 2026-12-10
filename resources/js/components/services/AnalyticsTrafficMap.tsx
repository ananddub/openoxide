import { cn } from '../../lib/utils';
import { countryColors, countryName, flag, share, type Ranked } from './analyticsFormat';
import { GRATICULE, LAND, MAP_HEIGHT, MAP_WIDTH, POINTS } from './analyticsWorldMap';

export default function AnalyticsTrafficMap({
    countries,
    total,
    active,
    onActive,
}: {
    /** Only rows with a country code, busiest first. */
    countries: Ranked[];
    total: number;
    active: string | null;
    onActive: (code: string | null) => void;
}) {
    const traffic = new Map(countries.map((row) => [row.value, row]));
    const colors = countryColors(countries);
    const hovered = active ? traffic.get(active) : undefined;
    const hoveredPoint = active ? POINTS[active] : undefined;

    return (
        <div className="relative w-full" onMouseLeave={() => onActive(null)}>
            <svg
                viewBox={`0 0 ${MAP_WIDTH} ${MAP_HEIGHT}`}
                className="block h-auto w-full"
                role="group"
                aria-label="World map of requests by country"
            >
                <path
                    d={GRATICULE}
                    fill="none"
                    className="stroke-foreground/[0.06]"
                    vectorEffect="non-scaling-stroke"
                />
                {LAND.map(([code, d], index) => {
                    const row = traffic.get(code);
                    return (
                        <g key={code || index}>
                            <path
                                d={d}
                                className="fill-muted-solid stroke-foreground/15"
                                strokeWidth={0.6}
                                vectorEffect="non-scaling-stroke"
                            />
                            {row && (
                                <path
                                    d={d}
                                    tabIndex={0}
                                    role="img"
                                    aria-label={`${countryName(code)}: ${row.requests} requests, ${share(row.requests, total)}`}
                                    className={cn(
                                        'cursor-pointer outline-none transition-[fill-opacity]',
                                        colors.get(code)?.fill,
                                        active === code ? 'stroke-foreground' : 'stroke-card',
                                    )}
                                    fillOpacity={active === code ? 1 : 0.7}
                                    strokeWidth={active === code ? 1.5 : 0.8}
                                    vectorEffect="non-scaling-stroke"
                                    onMouseEnter={() => onActive(code)}
                                    onMouseLeave={() => onActive(null)}
                                    onFocus={() => onActive(code)}
                                    onBlur={() => onActive(null)}
                                />
                            )}
                        </g>
                    );
                })}
            </svg>
            {hovered && hoveredPoint && (
                <div
                    className="pointer-events-none absolute z-10 rounded-lg border border-border bg-popover px-3 py-2 text-xs whitespace-nowrap text-popover-foreground shadow-lg"
                    style={{
                        left: `${(hoveredPoint[0] / MAP_WIDTH) * 100}%`,
                        top: `${(hoveredPoint[1] / MAP_HEIGHT) * 100}%`,
                        // Slides from left- to right-aligned across the map, so it never leaves it.
                        transform: `translate(-${(hoveredPoint[0] / MAP_WIDTH) * 100}%, calc(-100% - 14px))`,
                    }}
                >
                    <div className="flex items-center gap-1.5 font-medium">
                        <span className={cn('size-2 rounded-full', colors.get(hovered.value)?.bg)} />
                        {flag(hovered.value)} {countryName(hovered.value)}
                    </div>
                    <div className="mt-0.5 text-muted-foreground tabular-nums">
                        <span className="font-medium text-foreground">{hovered.requests.toLocaleString()}</span>{' '}
                        requests · {share(hovered.requests, total)}
                    </div>
                </div>
            )}
        </div>
    );
}
