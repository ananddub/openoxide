import { cn } from '../../lib/utils';

export function Switch({
    checked,
    onCheckedChange,
    disabled,
    'aria-label': label,
}: {
    checked: boolean;
    onCheckedChange: (checked: boolean) => void;
    disabled?: boolean;
    'aria-label': string;
}) {
    return (
        <button
            type="button"
            role="switch"
            aria-checked={checked}
            aria-label={label}
            disabled={disabled}
            onClick={() => onCheckedChange(!checked)}
            className={cn(
                'inline-flex h-5 w-9 shrink-0 cursor-pointer items-center rounded-full p-0.5 transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50',
                checked ? 'bg-primary' : 'bg-foreground/15',
            )}
        >
            <span
                className={cn(
                    'size-4 rounded-full bg-background shadow-sm transition-transform',
                    checked && 'translate-x-4',
                )}
            />
        </button>
    );
}
