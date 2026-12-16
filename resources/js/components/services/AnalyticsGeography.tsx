import { lazy, Suspense, useState } from 'react';
import { cn } from '../../lib/utils';
import { SlidingGroup } from '../ListKit';
import { countryColors, countryName, flag, isCountryCode, share, type Ranked } from './analyticsFormat';

// The outlines are ~130 kB, so only this panel pays for them.
const TrafficMap = lazy(() => import('./AnalyticsTrafficMap'));

export function AnalyticsGeography({
    countries,
    regions,
    total,
}: {
    countries: Ranked[];
    regions: Ranked[];
    total: number;
}) {
    const [view, setView] = useState<'countries' | 'regions'>('countries');
    const [active, setActive] = useState<string | null>(null);
    const located = countries.filter((row) => isCountryCode(row.value));
    const unlocated = countries.filter((row) => !isCountryCode(row.value));
    const colors = countryColors(located);
    const showRegions = view === 'regions' && regions.length > 0;
    const rows = showRegions ? regions : located;
    const peak = Math.max(1, ...rows.map((row) => row.requests));
    const unlocatedRequests = unlocated.reduce((sum, row) => sum + row.requests, 0);

    return (
        <section className="@container overflow-hidden rounded-xl border border-border bg-card">
            <header className="flex items-center justify-between gap-3 border-b border-border px-4 py-3">
                <div>
                    <h4 className="text-sm font-medium text-foreground">Regions &amp; geography</h4>
                    <p className="text-[11px] text-muted-foreground">Where requests come from</p>
                </div>
                {regions.length > 0 && (
                    <SlidingGroup activeKey={view} className="flex rounded-lg border border-border p-0.5">
                        {(['countries', 'regions'] as const).map((option) => (
                            <button
                                key={option}
                                type="button"
                                aria-pressed={view === option}
                                data-active={view === option}
                                onClick={() => setView(option)}
                                className={cn(
                                    'relative z-10 cursor-pointer rounded-md px-2.5 py-1 text-xs font-medium capitalize transition-colors duration-200 outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
                                    view === option ? 'text-foreground' : 'text-muted-foreground hover:text-foreground',
                                )}
                            >
                                {option}
                            </button>
                        ))}
                    </SlidingGroup>
                )}
            </header>
            <div className="grid @3xl:grid-cols-[minmax(0,1fr)_19rem]">
                <div className="relative flex items-center p-4">
                    <Suspense fallback={<div className="aspect-[1000/442] w-full animate-pulse rounded-lg bg-muted" />}>
                        <TrafficMap countries={located} total={total} active={active} onActive={setActive} />
                    </Suspense>
                    {located.length === 0 && (
                        <p className="absolute inset-x-0 bottom-3 text-center text-xs text-muted-foreground">
                            No request in this range could be placed on the map.
                        </p>
                    )}
                </div>
                <div className="flex flex-col border-t border-border p-3 @3xl:border-t-0 @3xl:border-l">
                    <div className="flex justify-between px-2 pb-1.5 text-[11px] font-medium text-muted-foreground">
                        <span>{showRegions ? 'Top regions' : 'Top countries'}</span>
                        <span>Requests · Share</span>
                    </div>
                    <ol className="flex flex-col">
                        {rows.map((row) => {
                            const code = row.value.split('-')[0];
                            const name = showRegions ? `${row.value} · ${countryName(code)}` : countryName(row.value);
                            // A region takes its country's colour; one outside the ranked countries stays neutral.
                            const color = colors.get(code)?.bg ?? 'bg-muted-foreground';
                            return (
                                <li
                                    key={row.value}
                                    onMouseEnter={() => setActive(code)}
                                    onMouseLeave={() => setActive(null)}
                                    className={cn(
                                        'rounded-md px-2 py-1.5 text-xs',
                                        !showRegions && active === row.value && 'bg-muted',
                                    )}
                                >
                                    <div className="flex items-center gap-2">
                                        <span aria-hidden className={cn('size-2 shrink-0 rounded-full', color)} />
                                        <span aria-hidden>{flag(code)}</span>
                                        <span className="min-w-0 flex-1 truncate text-foreground" title={name}>
                                            {name}
                                        </span>
                                        <span className="font-medium text-foreground tabular-nums">
                                            {row.requests.toLocaleString()}
                                        </span>
                                        <span className="w-11 text-right text-muted-foreground tabular-nums">
                                            {share(row.requests, total)}
                                        </span>
                                    </div>
                                    <div className="mt-1 h-1 overflow-hidden rounded-full bg-muted">
                                        <div
                                            className={cn('h-full rounded-full', color)}
                                            style={{ width: `${(row.requests / peak) * 100}%` }}
                                        />
                                    </div>
                                </li>
                            );
                        })}
                    </ol>
                    {unlocatedRequests > 0 && !showRegions && (
                        <div className="mt-auto px-2 pt-3">
                            <span
                                className="inline-flex items-center gap-1.5 rounded-full border border-border bg-muted px-2.5 py-1 text-[11px] text-muted-foreground tabular-nums"
                                title={unlocated.map((row) => `${countryName(row.value)}: ${row.requests}`).join(', ')}
                            >
                                <span className="size-1.5 rounded-full bg-muted-foreground" />
                                Local / Unknown · {unlocatedRequests.toLocaleString()} ·{' '}
                                {share(unlocatedRequests, total)}
                            </span>
                        </div>
                    )}
                </div>
            </div>
        </section>
    );
}
