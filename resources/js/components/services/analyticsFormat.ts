export const STATUS_CLASSES = [
    { key: 'status_2xx', label: '2xx', name: 'Success', color: 'bg-emerald-500', fill: 'fill-emerald-500' },
    { key: 'status_3xx', label: '3xx', name: 'Redirect', color: 'bg-sky-500', fill: 'fill-sky-500' },
    { key: 'status_4xx', label: '4xx', name: 'Client error', color: 'bg-amber-500', fill: 'fill-amber-500' },
    { key: 'status_5xx', label: '5xx', name: 'Server error', color: 'bg-red-500', fill: 'fill-red-500' },
] as const;

export type StatusCounts = Record<(typeof STATUS_CLASSES)[number]['key'], number>;

export interface Point extends StatusCounts {
    at: number;
    requests: number;
}

export interface Ranked {
    value: string;
    requests: number;
    bytes_sent: number;
}

export const RANGES = ['1h', '24h', '7d', '30d'] as const;
export type Range = (typeof RANGES)[number];

// One per ranked country; the report returns at most ten.
const COUNTRY_COLORS = [
    { fill: 'fill-emerald-500 dark:fill-emerald-400', bg: 'bg-emerald-500 dark:bg-emerald-400' },
    { fill: 'fill-blue-500 dark:fill-blue-400', bg: 'bg-blue-500 dark:bg-blue-400' },
    { fill: 'fill-violet-500 dark:fill-violet-400', bg: 'bg-violet-500 dark:bg-violet-400' },
    { fill: 'fill-amber-500 dark:fill-amber-400', bg: 'bg-amber-500 dark:bg-amber-400' },
    { fill: 'fill-rose-500 dark:fill-rose-400', bg: 'bg-rose-500 dark:bg-rose-400' },
    { fill: 'fill-cyan-500 dark:fill-cyan-400', bg: 'bg-cyan-500 dark:bg-cyan-400' },
    { fill: 'fill-orange-500 dark:fill-orange-400', bg: 'bg-orange-500 dark:bg-orange-400' },
    { fill: 'fill-fuchsia-500 dark:fill-fuchsia-400', bg: 'bg-fuchsia-500 dark:bg-fuchsia-400' },
    { fill: 'fill-lime-500 dark:fill-lime-400', bg: 'bg-lime-500 dark:bg-lime-400' },
    { fill: 'fill-indigo-500 dark:fill-indigo-400', bg: 'bg-indigo-500 dark:bg-indigo-400' },
] as const;

export type CountryColor = (typeof COUNTRY_COLORS)[number];

/** Colour by rank, so the map and the country list always agree. */
export function countryColors(countries: Ranked[]): Map<string, CountryColor> {
    return new Map(countries.map((row, rank) => [row.value, COUNTRY_COLORS[rank % COUNTRY_COLORS.length]]));
}

const regionNames = new Intl.DisplayNames(['en'], { type: 'region' });

/** `Private`, `Unknown` and Cloudflare's `T1` (Tor) are not places on a map. */
export function isCountryCode(code: string): boolean {
    return /^[A-Z]{2}$/.test(code);
}

export function countryName(code: string): string {
    if (code === 'T1') return 'Tor network';
    return isCountryCode(code) ? (regionNames.of(code) ?? code) : code;
}

export function flag(code: string): string {
    if (!isCountryCode(code)) return '🌐';
    return String.fromCodePoint(0x1f1a5 + code.charCodeAt(0), 0x1f1a5 + code.charCodeAt(1));
}

export function share(part: number, total: number): string {
    const percent = total > 0 ? (part / total) * 100 : 0;
    if (percent > 0 && percent < 0.1) return '<0.1%';
    return `${percent.toFixed(1)}%`;
}
