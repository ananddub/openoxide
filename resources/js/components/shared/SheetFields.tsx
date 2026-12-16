import { ChevronRight } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { cn } from '../../lib/utils';
import { Switch } from '../ui/switch';

export const SHEET_INPUT_CLS =
    'flex h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50';

export function SheetField({
    label,
    htmlFor,
    hint,
    error,
    optional,
    className,
    children,
}: {
    label: string;
    htmlFor?: string;
    hint?: ReactNode;
    error?: string;
    optional?: boolean;
    className?: string;
    children: ReactNode;
}) {
    return (
        <div className={cn('flex min-w-0 flex-col gap-1.5', className)}>
            <label htmlFor={htmlFor} className="text-xs font-medium text-foreground">
                {label}
                {optional && <span className="font-normal text-muted-foreground"> (optional)</span>}
            </label>
            {children}
            {error ? (
                <span className="text-[11px] leading-snug text-destructive">{error}</span>
            ) : (
                hint && <span className="text-[11px] leading-snug text-muted-foreground">{hint}</span>
            )}
        </div>
    );
}

export function SwitchRow({
    label,
    hint,
    checked,
    onChange,
}: {
    label: string;
    hint?: ReactNode;
    checked: boolean;
    onChange: (checked: boolean) => void;
}) {
    return (
        <div className="flex items-center justify-between gap-3 rounded-md border border-input bg-card px-3 py-2.5">
            <div className="flex min-w-0 flex-col gap-0.5">
                <span className="text-xs font-medium text-foreground">{label}</span>
                {hint && <span className="text-[11px] leading-snug text-muted-foreground">{hint}</span>}
            </div>
            <Switch aria-label={label} checked={checked} onCheckedChange={onChange} />
        </div>
    );
}

export function Disclosure({
    title = 'Advanced',
    defaultOpen = false,
    children,
}: {
    title?: string;
    defaultOpen?: boolean;
    children: ReactNode;
}) {
    const [open, setOpen] = useState(defaultOpen);
    return (
        <div className="flex flex-col gap-4">
            <button
                type="button"
                aria-expanded={open}
                onClick={() => setOpen(!open)}
                className="flex w-fit cursor-pointer items-center gap-1 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
            >
                <ChevronRight className={cn('size-3.5 transition-transform', open && 'rotate-90')} />
                {title}
            </button>
            {open && children}
        </div>
    );
}
