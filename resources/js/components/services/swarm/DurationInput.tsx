import { useEffect, useState } from 'react';
import { SearchSelect } from '../../ui/search-select';
import { PresetChips } from './fields';

const UNITS: Record<string, number> = {
    ns: 1,
    us: 1e3,
    ms: 1e6,
    s: 1e9,
    m: 60e9,
    h: 3600e9,
};

/** `"1m30s"` / `"500ms"` / `"10"` (seconds) -> nanoseconds; `null` when unparseable. */
export function parseDuration(text: string): number | null {
    const input = text.trim().toLowerCase();
    if (!input) return null;
    if (/^\d+(\.\d+)?$/.test(input)) return Math.round(Number(input) * UNITS.s);
    if (!/^(\d+(\.\d+)?(ns|us|ms|s|m|h))+$/.test(input)) return null;
    let total = 0;
    for (const [, amount, unit] of input.matchAll(/(\d+(?:\.\d+)?)(ns|us|ms|s|m|h)/g)) {
        total += Number(amount) * UNITS[unit];
    }
    return Math.round(total);
}

/** Nanoseconds -> shortest Go-style duration (`90e9` -> `"1m30s"`). */
export function formatDuration(ns: number): string {
    if (ns === 0) return '0s';
    if (ns % UNITS.s === 0) {
        let seconds = ns / UNITS.s;
        const hours = Math.floor(seconds / 3600);
        seconds -= hours * 3600;
        const minutes = Math.floor(seconds / 60);
        seconds -= minutes * 60;
        return `${hours ? `${hours}h` : ''}${minutes ? `${minutes}m` : ''}${seconds ? `${seconds}s` : ''}`;
    }
    if (ns % UNITS.ms === 0) return `${ns / UNITS.ms}ms`;
    return `${ns}ns`;
}

export const DEFAULT_PRESETS = ['0s', '5s', '10s', '30s', '1m', '5m'];

interface DurationInputProps {
    value: number | undefined;
    onChange: (ns: number | undefined) => void;
    placeholder?: string;
    presets?: string[];
    id?: string;
    'aria-label'?: string;
}

type Unit = 'ms' | 's' | 'm' | 'h';

const UNIT_OPTIONS: { value: Unit; label: string }[] = [
    { value: 'ms', label: 'ms' },
    { value: 's', label: 'sec' },
    { value: 'm', label: 'min' },
    { value: 'h', label: 'hr' },
];

/** The largest unit that divides `ns` evenly, so 90s reads `90 s` and 2m reads `2 m`. */
function split(ns: number): { amount: number; unit: Unit } {
    if (ns !== 0 && ns % UNITS.h === 0) return { amount: ns / UNITS.h, unit: 'h' };
    if (ns !== 0 && ns % UNITS.m === 0) return { amount: ns / UNITS.m, unit: 'm' };
    if (ns % UNITS.s === 0) return { amount: ns / UNITS.s, unit: 's' };
    return { amount: ns / UNITS.ms, unit: 'ms' };
}

/** A number with a compact inline unit dropdown, so nobody types `10s` by hand. Stores nanoseconds. */
export function DurationInput({
    value,
    onChange,
    placeholder = '30',
    presets = DEFAULT_PRESETS,
    id,
    'aria-label': label,
}: DurationInputProps) {
    const initial = value === undefined ? undefined : split(value);
    const [amount, setAmount] = useState<number | undefined>(initial?.amount);
    const [unit, setUnit] = useState<Unit>(initial?.unit ?? 's');

    useEffect(() => {
        const current = amount === undefined ? undefined : Math.round(amount * UNITS[unit]);
        if (current === value) return;
        const next = value === undefined ? undefined : split(value);
        setAmount(next?.amount);
        if (next) setUnit(next.unit);
        // Only an outside change (a preset chip, a reload) should rewrite what the user typed.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [value]);

    const commit = (nextAmount: number | undefined, nextUnit: Unit) => {
        setAmount(nextAmount);
        setUnit(nextUnit);
        onChange(nextAmount === undefined ? undefined : Math.round(nextAmount * UNITS[nextUnit]));
    };

    const name = label ?? 'Duration';

    return (
        <div className="flex flex-col gap-2">
            <div className="flex h-9 w-full items-stretch overflow-hidden rounded-md border border-input bg-card shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 focus-within:border-foreground/40 focus-within:ring-2 focus-within:ring-ring/30">
                <input
                    id={id}
                    type="number"
                    inputMode="decimal"
                    aria-label={name}
                    min={0}
                    step={1}
                    value={amount ?? ''}
                    placeholder={placeholder}
                    className="min-w-0 flex-1 bg-transparent px-3 font-mono text-sm tabular-nums outline-none [appearance:textfield] placeholder:text-muted-foreground/60 [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                    onChange={(event) =>
                        commit(event.target.value === '' ? undefined : Math.max(0, Number(event.target.value)), unit)
                    }
                />
                <SearchSelect
                    aria-label={`${name} unit`}
                    className="h-full w-[4.5rem] shrink-0 rounded-none border-0 border-l border-input bg-transparent text-xs text-muted-foreground shadow-none focus-visible:ring-0"
                    searchable={false}
                    value={unit}
                    options={UNIT_OPTIONS}
                    onValueChange={(next) => commit(amount, next as Unit)}
                />
            </div>
            {presets.length > 0 && (
                <PresetChips
                    label={`${name} presets`}
                    presets={presets.map((preset) => ({ value: preset }))}
                    value={value === undefined ? undefined : formatDuration(value)}
                    onPick={(preset) => {
                        const ns = parseDuration(preset);
                        if (ns !== null) onChange(ns);
                    }}
                />
            )}
        </div>
    );
}
