import { ChevronRight, Eye, EyeOff } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { cn } from '../../lib/utils';
import { Switch } from '../ui/switch';

import { INPUT_CLS } from '../services/types';

export { INPUT_CLS, TEXTAREA_CLS } from '../services/types';

export function Field({
    label,
    hint,
    error,
    optional,
    className,
    children,
}: {
    label: string;
    hint?: ReactNode;
    error?: string;
    optional?: boolean;
    className?: string;
    children: ReactNode;
}) {
    return (
        <div className={cn('flex min-w-0 flex-col gap-1.5', className)}>
            <span className="text-xs font-medium text-foreground">
                {label}
                {optional && <span className="font-normal text-muted-foreground"> (optional)</span>}
            </span>
            {children}
            {error ? (
                <span className="text-[11px] leading-snug text-destructive">{error}</span>
            ) : (
                hint && <span className="text-[11px] leading-snug text-muted-foreground">{hint}</span>
            )}
        </div>
    );
}

export function FieldRow({ children }: { children: ReactNode }) {
    return <div className="flex flex-col gap-4">{children}</div>;
}

export function SwitchRow({
    label,
    hint,
    checked,
    onChange,
}: {
    label: string;
    hint: string;
    checked: boolean;
    onChange: (checked: boolean) => void;
}) {
    return (
        <div className="flex items-center justify-between gap-3 rounded-md border border-input bg-card px-3 py-2.5">
            <div className="flex flex-col gap-0.5">
                <span className="text-xs font-medium text-foreground">{label}</span>
                <span className="text-[11px] leading-snug text-muted-foreground">{hint}</span>
            </div>
            <Switch aria-label={label} checked={checked} onCheckedChange={onChange} />
        </div>
    );
}

export function Advanced({
    defaultOpen = false,
    invalid = false,
    title = 'Advanced',
    children,
}: {
    defaultOpen?: boolean;
    invalid?: boolean;
    title?: string;
    children: ReactNode;
}) {
    const [open, setOpen] = useState(defaultOpen);
    return (
        <div className="flex flex-col gap-4">
            <button
                type="button"
                aria-expanded={open || invalid}
                onClick={() => setOpen(!open)}
                className="flex w-fit cursor-pointer items-center gap-1 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
            >
                <ChevronRight className={cn('size-3.5 transition-transform', (open || invalid) && 'rotate-90')} />
                {title}
            </button>
            {(open || invalid) && children}
        </div>
    );
}

export function SecretInput({
    value,
    onChange,
    placeholder,
    name,
    label,
    required,
}: {
    value: string;
    onChange: (value: string) => void;
    placeholder?: string;
    name?: string;
    label: string;
    required?: boolean;
}) {
    const [shown, setShown] = useState(false);
    return (
        <div className="relative flex w-full items-center">
            <input
                name={name}
                type={shown ? 'text' : 'password'}
                autoComplete="new-password"
                value={value}
                onChange={(e) => onChange(e.target.value)}
                placeholder={placeholder}
                required={required}
                className={cn(INPUT_CLS, 'pr-10 font-mono')}
            />
            <button
                type="button"
                aria-label={`${shown ? 'Hide' : 'Show'} ${label}`}
                onClick={() => setShown(!shown)}
                className="absolute right-2 flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted/50 hover:text-foreground"
            >
                {shown ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
            </button>
        </div>
    );
}
