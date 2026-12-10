// Temporary demo data behind the Analytics "Sample data" toggle.
import { RANGES, type Point, type Range, type Ranked } from './analyticsFormat';

const WINDOWS: Record<Range, { step: number; points: number; perPoint: number }> = {
    '1h': { step: 60, points: 60, perPoint: 42 },
    '24h': { step: 1_800, points: 48, perPoint: 1_150 },
    '7d': { step: 21_600, points: 28, perPoint: 12_800 },
    '30d': { step: 86_400, points: 30, perPoint: 49_000 },
};

const BYTES_PER_REQUEST = 18_400;

const COUNTRIES: [string, number][] = [
    ['IN', 0.38],
    ['US', 0.22],
    ['DE', 0.1],
    ['GB', 0.08],
    ['SG', 0.07],
    ['CA', 0.05],
    ['JP', 0.04],
    ['AU', 0.03],
    ['Unknown', 0.03],
];

const REGIONS: [string, number][] = [
    ['IN-MH', 0.13],
    ['IN-KA', 0.11],
    ['US-CA', 0.09],
    ['IN-DL', 0.08],
    ['DE-HE', 0.06],
    ['US-VA', 0.06],
    ['GB-ENG', 0.07],
    ['SG-01', 0.05],
    ['IN-JK', 0.03],
    ['CA-ON', 0.03],
];

/** Path, share of requests, share of bytes sent. */
const PATHS: [string, number, number][] = [
    ['/', 0.27, 0.19],
    ['/api/v1/workflows', 0.21, 0.17],
    ['/api/v1/executions', 0.17, 0.14],
    ['/assets/app.js', 0.13, 0.45],
    ['/login', 0.08, 0.04],
    ['/health', 0.07, 0.001],
];

const sum = (series: Point[], key: keyof Point) => series.reduce((total, point) => total + point[key], 0);

export function sampleReport(range: Range) {
    const { step, points, perPoint } = WINDOWS[range];
    const now = Math.floor(Date.now() / 1000);
    const since = now - (now % step) + step - points * step;
    const seed = RANGES.indexOf(range);

    // Sine waves rather than randomness, so toggling twice shows the same chart.
    const series: Point[] = Array.from({ length: points }, (_, index) => {
        const wave = 1 + 0.35 * Math.sin(index / 5 + seed) + 0.15 * Math.sin(index * 1.7);
        const total = Math.round(perPoint * wave);
        const status_3xx = Math.round(total * 0.07);
        const status_4xx = Math.round(total * (0.021 + 0.008 * Math.sin(index / 3)));
        const status_5xx = Math.round(total * (index % 17 === 11 ? 0.025 : 0.003));
        return {
            at: since + index * step,
            requests: total,
            status_2xx: total - status_3xx - status_4xx - status_5xx,
            status_3xx,
            status_4xx,
            status_5xx,
        };
    });

    const requests = sum(series, 'requests');
    const bytes_sent = requests * BYTES_PER_REQUEST;
    const ranked = (value: string, share: number, byteShare = share): Ranked => ({
        value,
        requests: Math.round(requests * share),
        bytes_sent: Math.round(bytes_sent * byteShare),
    });

    return {
        range,
        step_seconds: step,
        live_visitors: 14,
        summary: {
            requests,
            status_2xx: sum(series, 'status_2xx'),
            status_3xx: sum(series, 'status_3xx'),
            status_4xx: sum(series, 'status_4xx'),
            status_5xx: sum(series, 'status_5xx'),
            bytes_sent,
            error_rate: (sum(series, 'status_4xx') + sum(series, 'status_5xx')) / requests,
            avg_latency_ms: [118, 142, 156, 171][seed],
        },
        series,
        countries: COUNTRIES.map(([value, share]) => ranked(value, share)),
        regions: REGIONS.map(([value, share]) => ranked(value, share)).sort((a, b) => b.requests - a.requests),
        paths: PATHS.map(([value, share, byteShare]) => ranked(value, share, byteShare)),
    };
}
