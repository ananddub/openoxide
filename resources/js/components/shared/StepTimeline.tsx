import { Check } from 'lucide-react';
import type { ReactNode } from 'react';
import { cn } from '../../lib/utils';

export type WizardStep = { id: string; label: string; summary?: string };

/** Progressive form: only the current step is open; earlier ones collapse to the choice made. */
export function StepTimeline({
    steps,
    idx,
    reached,
    onJump,
    children,
}: {
    steps: WizardStep[];
    idx: number;
    /** Furthest step visited; everything up to it can be reopened. */
    reached: number;
    onJump: (index: number) => void;
    children: ReactNode;
}) {
    return (
        <ol className="flex flex-col">
            {steps.map((s, i) => {
                const active = i === idx;
                const done = !active && i < reached;
                const lastRow = i === steps.length - 1;
                return (
                    <li key={s.id} className="relative flex gap-3" aria-current={active ? 'step' : undefined}>
                        {!lastRow && (
                            <span
                                aria-hidden
                                className={cn(
                                    'absolute top-8 bottom-1 left-3 w-px',
                                    done ? 'bg-primary/40' : 'bg-border',
                                )}
                            />
                        )}
                        <span
                            aria-hidden
                            className={cn(
                                'mt-1 flex size-6 shrink-0 items-center justify-center rounded-full border text-[11px] font-semibold transition-colors duration-200',
                                active && 'border-primary bg-primary text-primary-foreground',
                                done && 'border-primary/40 bg-primary/10 text-primary',
                                !active && !done && 'text-muted-foreground/60',
                            )}
                        >
                            {done ? <Check className="size-3.5" /> : i + 1}
                        </span>
                        <div className={cn('min-w-0 flex-1', !lastRow && 'pb-4')}>
                            <button
                                type="button"
                                disabled={active || i > reached}
                                onClick={() => onJump(i)}
                                className="group flex min-h-8 w-full items-center gap-3 rounded-md text-start outline-none enabled:cursor-pointer focus-visible:ring-2 focus-visible:ring-ring/50"
                            >
                                <span
                                    className={cn(
                                        'shrink-0 text-sm',
                                        active ? 'font-semibold text-foreground' : 'text-muted-foreground',
                                    )}
                                >
                                    {s.label}
                                </span>
                                {!active && i <= reached && (
                                    <>
                                        <span className="min-w-0 flex-1 truncate text-end text-[13px] text-foreground">
                                            {s.summary}
                                        </span>
                                        <span className="shrink-0 text-xs text-muted-foreground underline-offset-4 group-hover:text-foreground group-hover:underline">
                                            Edit
                                        </span>
                                    </>
                                )}
                            </button>
                            {active && (
                                <div className="animate-in pt-2 duration-200 fade-in-0 slide-in-from-top-1">
                                    {children}
                                </div>
                            )}
                        </div>
                    </li>
                );
            })}
        </ol>
    );
}

/** The one selectable card used by every wizard choice. `stacked` is the tile form for grids. */
export function OptionRow({
    selected,
    onClick,
    icon,
    title,
    subtitle,
    meta,
    stacked,
    disabled,
}: {
    selected: boolean;
    onClick: () => void;
    icon?: ReactNode;
    title: string;
    subtitle?: ReactNode;
    meta?: string;
    stacked?: boolean;
    disabled?: boolean;
}) {
    return (
        <button
            type="button"
            onClick={onClick}
            disabled={disabled}
            aria-pressed={selected}
            className={cn(
                'relative flex w-full cursor-pointer rounded-xl border bg-card text-start transition-[border-color,background-color,box-shadow] duration-150 outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
                stacked ? 'flex-col items-start gap-3 p-4' : 'items-center gap-3 px-3.5 py-3',
                selected
                    ? 'border-foreground/70 ring-1 ring-foreground/70'
                    : 'hover:border-foreground/25 hover:bg-muted/30',
                disabled && 'cursor-not-allowed opacity-60',
            )}
        >
            {icon && (
                <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border bg-muted/40 text-foreground">
                    {icon}
                </span>
            )}
            <span className="min-w-0 flex-1">
                <span className="block text-sm font-medium text-foreground">{title}</span>
                {subtitle && (
                    <span className="mt-0.5 block text-xs leading-relaxed text-muted-foreground">{subtitle}</span>
                )}
            </span>
            {meta && <span className="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">{meta}</span>}
            <span
                aria-hidden
                className={cn(
                    'flex size-[18px] shrink-0 items-center justify-center rounded-full border transition-colors',
                    stacked && 'absolute top-3 right-3',
                    selected ? 'border-primary bg-primary text-primary-foreground' : 'border-foreground/25',
                )}
            >
                {selected && <Check className="size-3" strokeWidth={3} />}
            </span>
        </button>
    );
}

export function WizardField({
    label,
    htmlFor,
    hint,
    error,
    required,
    optional,
    children,
}: {
    label: string;
    htmlFor?: string;
    hint?: ReactNode;
    error?: string;
    required?: boolean;
    optional?: boolean;
    children: ReactNode;
}) {
    return (
        <div className="flex flex-col gap-1.5">
            <label htmlFor={htmlFor} className="text-xs font-semibold text-foreground">
                {label}
                {required && <span className="text-primary"> *</span>}
                {optional && <span className="text-[12px] font-normal text-muted-foreground"> (optional)</span>}
            </label>
            {children}
            {error ? (
                <p className="text-[13px] leading-relaxed text-destructive">{error}</p>
            ) : (
                hint && <p className="text-[13px] leading-relaxed text-muted-foreground">{hint}</p>
            )}
        </div>
    );
}
