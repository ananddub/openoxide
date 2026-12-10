import { Check } from 'lucide-react';
import { cn } from '../../lib/utils';

export function Checkbox({
    checked,
    onCheckedChange,
    disabled,
    id,
    className,
}: {
    checked: boolean;
    onCheckedChange: (checked: boolean) => void;
    disabled?: boolean;
    id?: string;
    className?: string;
}) {
    return (
        <button
            id={id}
            type="button"
            role="checkbox"
            aria-checked={checked}
            disabled={disabled}
            onClick={(e) => {
                e.stopPropagation();
                if (!disabled) onCheckedChange(!checked);
            }}
            className={cn(
                'inline-flex size-4 shrink-0 cursor-pointer items-center justify-center rounded-[4px] border transition-colors focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:outline-none disabled:cursor-not-allowed disabled:opacity-50',
                checked
                    ? 'border-primary bg-primary text-primary-foreground'
                    : 'border-border bg-background hover:border-foreground/40',
                className,
            )}
        >
            {checked && <Check className="size-3" strokeWidth={2.75} />}
        </button>
    );
}
