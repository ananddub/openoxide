import { Minus, Plus, Trash2 } from 'lucide-react';
import { createContext, type ReactNode, useContext } from 'react';
import { cn } from '../../../lib/utils';
import { Button } from '../../ui/button';
import { INPUT_SURFACE_CLS } from '../../ui/input';
import { SearchSelect } from '../../ui/search-select';

/** Server validation errors keyed by field path, plus a record of which paths a rendered field already shows. */
export interface FieldErrors {
    errors: Record<string, string>;
    shown: Set<string>;
}

export const FieldErrorsContext = createContext<FieldErrors>({
    errors: {},
    shown: new Set(),
});

/** The server's message for `path` (`update_config.Order`), marking it as shown inline. */
export function useFieldError(path: string | undefined): string | undefined {
    const { errors, shown } = useContext(FieldErrorsContext);
    if (!path || !(path in errors)) return undefined;
    shown.add(path);
    return errors[path];
}

/** Inline error for a row that has no `Field` wrapper, such as one port or one constraint. */
export function RowError({ path }: { path: string }) {
    const error = useFieldError(path);
    return error ? <p className="text-[11px] leading-snug text-destructive">{error}</p> : null;
}

export function Field({
    label,
    hint,
    error,
    path,
    className,
    children,
}: {
    label: string;
    hint?: string;
    error?: string;
    /** Server error path this field answers for, e.g. `update_config.Order`. */
    path?: string;
    className?: string;
    children: ReactNode;
}) {
    const serverError = useFieldError(path);
    const shownError = error ?? serverError;
    return (
        <div className={cn('flex min-w-0 flex-col gap-1.5', className)} data-invalid={shownError ? '' : undefined}>
            <span className="text-xs font-medium text-foreground">{label}</span>
            {children}
            {hint && !shownError && <span className="text-[11px] leading-snug text-muted-foreground">{hint}</span>}
            {shownError && <span className="text-[11px] leading-snug text-destructive">{shownError}</span>}
        </div>
    );
}

export function NumberField({
    label,
    hint,
    value,
    onChange,
    min = 0,
    max,
    step,
    placeholder,
}: {
    label: string;
    hint?: string;
    value: number | undefined;
    onChange: (value: number | undefined) => void;
    min?: number;
    max?: number;
    step?: number;
    placeholder?: string;
}) {
    return (
        <Field label={label} hint={hint}>
            <input
                type="number"
                aria-label={label}
                min={min}
                max={max}
                step={step}
                value={value ?? ''}
                placeholder={placeholder}
                className={INPUT_SURFACE_CLS}
                onChange={(event) => onChange(event.target.value === '' ? undefined : Number(event.target.value))}
            />
        </Field>
    );
}

/** Compact dropdown that renders in a portal, so it never clips inside a sheet. */
export function OptionSelect({
    value,
    onChange,
    options,
    label,
    className,
}: {
    value: string;
    onChange: (value: string) => void;
    options: string[];
    label: string;
    className?: string;
}) {
    return (
        <SearchSelect
            aria-label={label}
            className={className}
            searchable={false}
            value={value}
            options={options.map((option) => ({ value: option, label: option }))}
            onValueChange={onChange}
        />
    );
}

export function SelectField({
    label,
    hint,
    path,
    value,
    onChange,
    options,
    placeholder = 'Default',
}: {
    label: string;
    hint?: string;
    path?: string;
    value: string | undefined;
    onChange: (value: string | undefined) => void;
    options: (string | { value: string; label: string })[];
    placeholder?: string;
}) {
    const normalized = options.map((option) =>
        typeof option === 'string' ? { value: option, label: option } : option,
    );
    return (
        <Field label={label} hint={hint} path={path}>
            <SearchSelect
                aria-label={label}
                searchable={options.length > 8}
                value={value ?? ''}
                options={[{ value: '', label: placeholder }, ...normalized]}
                onValueChange={(next) => onChange(next || undefined)}
            />
        </Field>
    );
}

export function FormGrid({ children }: { children: ReactNode }) {
    return <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">{children}</div>;
}

/** Drops `undefined` fields and returns `undefined` when nothing is left, so empty sections aren't saved. */
export function compact<T extends object>(value: T): T | undefined {
    const entries = Object.entries(value).filter(([, v]) => v !== undefined && !(Array.isArray(v) && v.length === 0));
    return entries.length ? (Object.fromEntries(entries) as T) : undefined;
}

const roundStep = (n: number) => Math.round(n * 1e6) / 1e6;

const STEPPER_BUTTON_CLS =
    'flex h-full w-9 shrink-0 cursor-pointer items-center justify-center text-muted-foreground transition-colors hover:bg-muted hover:text-foreground disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent';

/** Minus / number / plus control. Buttons clamp to min/max; typing accepts any value (clamped to max only). */
export function NumberStepper({
    label,
    value,
    onChange,
    step = 1,
    min = 0,
    max,
    placeholder,
    inline,
}: {
    label: string;
    value: number | undefined;
    onChange: (value: number | undefined) => void;
    step?: number;
    min?: number;
    max?: number;
    placeholder?: string;
    /** Rendered inside the same bordered bar, between the number and the plus button (e.g. a unit dropdown). */
    inline?: ReactNode;
}) {
    const current = value ?? 0;
    const clamp = (n: number) => Math.min(max ?? Infinity, Math.max(min, roundStep(n)));
    const lower = label.toLowerCase();

    return (
        <div className="flex h-9 w-full items-stretch overflow-hidden rounded-md border border-input bg-card shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 focus-within:border-foreground/40 focus-within:ring-2 focus-within:ring-ring/30">
            <button
                type="button"
                aria-label={`Decrease ${lower}`}
                className={cn(STEPPER_BUTTON_CLS, 'border-r border-input')}
                disabled={value !== undefined && current <= min}
                onClick={() => onChange(clamp(current - step))}
            >
                <Minus className="size-4" />
            </button>
            <input
                type="number"
                aria-label={label}
                min={min}
                max={max}
                step={step}
                value={value ?? ''}
                placeholder={placeholder}
                className="min-w-0 flex-1 bg-transparent text-center font-mono text-sm tabular-nums outline-none [appearance:textfield] [&::-webkit-inner-spin-button]:appearance-none [&::-webkit-outer-spin-button]:appearance-none"
                onChange={(event) => {
                    if (event.target.value === '') return onChange(undefined);
                    const typed = Number(event.target.value);
                    onChange(max === undefined ? typed : Math.min(max, typed));
                }}
            />
            {inline}
            <button
                type="button"
                aria-label={`Increase ${lower}`}
                className={cn(STEPPER_BUTTON_CLS, 'border-l border-input')}
                disabled={max !== undefined && current >= max}
                onClick={() => onChange(clamp(current + step))}
            >
                <Plus className="size-4" />
            </button>
        </div>
    );
}

/** One-click preset chips; the chip matching `value` is highlighted. */
export function PresetChips<T extends string | number>({
    presets,
    value,
    onPick,
    label,
}: {
    presets: { value: T; label?: string }[];
    value: T | undefined;
    onPick: (value: T) => void;
    label: string;
}) {
    return (
        <div role="group" aria-label={label} className="flex flex-wrap gap-1.5">
            {presets.map((preset) => {
                const active = preset.value === value;
                return (
                    <button
                        key={String(preset.value)}
                        type="button"
                        aria-pressed={active}
                        onClick={() => onPick(preset.value)}
                        className={cn(
                            'cursor-pointer rounded-md border px-2 py-0.5 font-mono text-[11px] transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/30',
                            active
                                ? 'border-primary/50 bg-primary/10 text-foreground'
                                : 'border-border/60 text-muted-foreground hover:border-border hover:bg-muted/40 hover:text-foreground',
                        )}
                    >
                        {preset.label ?? String(preset.value)}
                    </button>
                );
            })}
        </div>
    );
}

/** Single choice with a one-line hint per option: a full-width segmented bar for two options, a dropdown for more. Clicking the active option clears it when `clearable`. */
export function SegmentedField<T extends string>({
    label,
    hint,
    path,
    value,
    options,
    onChange,
    clearable = false,
}: {
    label: string;
    hint?: string;
    path?: string;
    value: T | undefined;
    options: { value: T; label: string; hint?: string }[];
    onChange: (value: T | undefined) => void;
    clearable?: boolean;
}) {
    const active = options.find((option) => option.value === value);
    return (
        <Field label={label} hint={active?.hint ?? hint} path={path}>
            {options.length > 2 ? (
                <SearchSelect
                    aria-label={label}
                    searchable={false}
                    value={value ?? ''}
                    options={[
                        ...(clearable ? [{ value: '', label: 'Default' }] : []),
                        ...options.map((option) => ({ value: option.value, label: option.label })),
                    ]}
                    onValueChange={(next) => onChange((next || undefined) as T | undefined)}
                />
            ) : (
                <div
                    role="radiogroup"
                    aria-label={label}
                    className="grid h-9 w-full auto-cols-fr grid-flow-col gap-0.5 rounded-md border border-border bg-muted/40 p-0.5"
                >
                    {options.map((option) => (
                        <button
                            key={option.value}
                            type="button"
                            role="radio"
                            aria-checked={option.value === value}
                            onClick={() => onChange(clearable && option.value === value ? undefined : option.value)}
                            className={cn(
                                'cursor-pointer rounded px-3 text-sm transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/30',
                                option.value === value
                                    ? 'bg-background font-medium text-foreground shadow-sm'
                                    : 'text-muted-foreground hover:text-foreground',
                            )}
                        >
                            {option.label}
                        </button>
                    ))}
                </div>
            )}
        </Field>
    );
}

/** Muted placeholder shown while an optional list is empty. */
export function EmptyNote({ children }: { children: ReactNode }) {
    return (
        <p className="rounded-md border border-dashed border-border px-3 py-2.5 text-xs leading-snug text-muted-foreground">
            {children}
        </p>
    );
}

export function RemoveButton({ label, onClick }: { label: string; onClick: () => void }) {
    return (
        <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={label}
            className="shrink-0 text-muted-foreground hover:text-destructive"
            onClick={onClick}
        >
            <Trash2 />
        </Button>
    );
}

/** Primary add button plus optional one-click presets, shown only while `showPresets` is true. */
export function AddRow({
    label,
    onAdd,
    presets = [],
    onPreset,
    showPresets = true,
}: {
    label: string;
    onAdd: () => void;
    presets?: string[];
    onPreset?: (preset: string) => void;
    showPresets?: boolean;
}) {
    return (
        <div className="flex flex-wrap items-center gap-1.5">
            <Button type="button" variant="outline" size="sm" onClick={onAdd}>
                <Plus /> {label}
            </Button>
            {showPresets &&
                presets.map((preset) => (
                    <Button
                        key={preset}
                        type="button"
                        variant="ghost"
                        size="sm"
                        className="font-mono text-muted-foreground"
                        onClick={() => onPreset?.(preset)}
                    >
                        {preset}
                    </Button>
                ))}
        </div>
    );
}

/** Titled group inside a sheet form, matching the Networks layout. */
export function FormSection({
    title,
    hint,
    path,
    children,
}: {
    title: string;
    hint?: string;
    path?: string;
    children: ReactNode;
}) {
    const error = useFieldError(path);
    return (
        <section className="flex flex-col gap-2">
            <div className="flex flex-col gap-0.5">
                <h3 className="text-xs font-medium text-foreground">{title}</h3>
                {hint && <p className="text-[11px] leading-snug text-muted-foreground">{hint}</p>}
            </div>
            {children}
            {error && <p className="text-[11px] leading-snug text-destructive">{error}</p>}
        </section>
    );
}

/** A heads-up shown before saving, for combinations Swarm will reject or that risk downtime. */
export function Notice({ children, tone = 'warning' }: { children: ReactNode; tone?: 'warning' | 'info' }) {
    return (
        <p
            role="note"
            className={cn(
                'rounded-md border px-3 py-2 text-xs leading-snug',
                tone === 'warning'
                    ? 'border-amber-500/40 bg-amber-500/10 text-amber-700 dark:text-amber-300'
                    : 'border-border bg-muted/40 text-muted-foreground',
            )}
        >
            {children}
        </p>
    );
}
