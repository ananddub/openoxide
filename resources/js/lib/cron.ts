export const CRON_PRESETS = [
    { label: 'Every minute', expr: '* * * * *' },
    { label: 'Every 5 min', expr: '*/5 * * * *' },
    { label: 'Every 15 min', expr: '*/15 * * * *' },
    { label: 'Every 30 min', expr: '*/30 * * * *' },
    { label: 'Hourly', expr: '0 * * * *' },
    { label: 'Every 6 hours', expr: '0 */6 * * *' },
    { label: 'Daily 00:00', expr: '0 0 * * *' },
    { label: 'Daily 02:00', expr: '0 2 * * *' },
    { label: 'Weekly', expr: '0 0 * * 0' },
    { label: 'Monthly', expr: '0 0 1 * *' },
];

const MONTHS = 'JAN|FEB|MAR|APR|MAY|JUN|JUL|AUG|SEP|OCT|NOV|DEC';
const DAYS = 'SUN|MON|TUE|WED|THU|FRI|SAT';

// Mirrors the syntax of the `cronexpr` crate that decides when a job is due.
const FIELDS = [
    { name: 'minute', min: 0, max: 59 },
    { name: 'hour', min: 0, max: 23 },
    { name: 'day of month', min: 1, max: 31, extra: /^(L|\d+W)$/i },
    { name: 'month', min: 1, max: 12, names: MONTHS },
    {
        name: 'day of week',
        min: 0,
        max: 7,
        names: DAYS,
        extra: /^([0-7]L|[0-7]#[1-5]|(SUN|MON|TUE|WED|THU|FRI|SAT)(L|#[1-5]))$/i,
    },
];

function isValidItem(item: string, { min, max, names, extra }: (typeof FIELDS)[number]): boolean {
    if (extra?.test(item)) return !/^\d+W$/i.test(item) || (parseInt(item) >= min && parseInt(item) <= max);
    const value = names ? `(?:\\d+|${names})` : '\\d+';
    const match = new RegExp(`^(?:\\*|(${value})(?:-(${value}))?)(?:/(\\d+))?$`, 'i').exec(item);
    if (!match) return false;
    const [, from, to, step] = match;
    if (/^\d+$/.test(from ?? '') && /^\d+$/.test(to ?? '') && Number(from) > Number(to)) return false;
    const inRange = (n: string) => !/^\d+$/.test(n) || (Number(n) >= min && Number(n) <= max);
    return (
        [from, to].every((n) => n === undefined || inRange(n)) && (step === undefined || (+step >= 1 && inRange(step)))
    );
}

/** Why an expression would never run, or `null` when it is a valid five-field expression. */
export function cronError(cron: string): string | null {
    const fields = cron.trim().split(/\s+/).filter(Boolean);
    if (fields.length !== 5) {
        return `Expected 5 fields (minute hour day month weekday), got ${fields.length}.`;
    }
    const invalid = FIELDS.find((spec, i) => !fields[i].split(',').every((item) => isValidItem(item, spec)));
    return invalid ? `Invalid ${invalid.name} field.` : null;
}

const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun'];

/** Plain words for the common expressions, or `null` for anything else, naming the zone times are read in. */
export function describeCron(cron: string, timezone = 'UTC'): string | null {
    if (cronError(cron)) return null;
    const [minute, hour, day, month, weekday] = cron.trim().split(/\s+/);
    const pad = (value: string) => value.padStart(2, '0');
    const isNumber = (value: string) => /^\d+$/.test(value);
    // `*/n` is only a steady interval when n divides the range.
    const step = (value: string, range: number) => {
        const n = Number(/^\*\/(\d+)$/.exec(value)?.[1]);
        return range % n === 0 ? n : null;
    };
    const everyDay = day === '*' && month === '*' && weekday === '*';

    if (everyDay && hour === '*') {
        if (minute === '*') return 'Every minute';
        const n = step(minute, 60);
        if (n) return n === 1 ? 'Every minute' : `Every ${n} min`;
        if (isNumber(minute)) return Number(minute) === 0 ? 'Hourly' : `Hourly at :${pad(minute)}`;
    }
    if (!isNumber(minute)) return null;

    const hours = step(hour, 24);
    if (everyDay && hours) {
        const every = hours === 1 ? 'Hourly' : `Every ${hours} hours`;
        return Number(minute) === 0 ? every : `${every} at :${pad(minute)}`;
    }
    if (!/^\d+(,\d+)?$/.test(hour)) return null;

    const time = `${hour
        .split(',')
        .map((h) => `${pad(h)}:${pad(minute)}`)
        .join(', ')} ${timezone}`;
    if (everyDay) return `Daily at ${time}`;
    if (month === '*' && day === '*') {
        if (weekday === '1-5') return `Weekdays at ${time}`;
        if (weekday === '0,6' || weekday === '6,0') return `Weekends at ${time}`;
        return isNumber(weekday) ? `${WEEKDAYS[Number(weekday)]} at ${time}` : null;
    }
    if (weekday !== '*' || !isNumber(day)) return null;
    if (month === '*') return `Monthly, day ${day} at ${time}`;
    if (month === '*/3') return `Quarterly, day ${day} at ${time}`;
    return isNumber(month) ? `Yearly, ${month}/${day} (month/day) at ${time}` : null;
}
