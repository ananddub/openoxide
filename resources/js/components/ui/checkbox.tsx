import { cn } from '../../lib/utils';

export function Checkbox({
    checked,
    onCheckedChange,
    indeterminate = false,
    disabled,
    id,
    className,
    'aria-label': ariaLabel,
}: {
    checked: boolean;
    onCheckedChange: (checked: boolean) => void;
    indeterminate?: boolean;
    disabled?: boolean;
    id?: string;
    className?: string;
    'aria-label'?: string;
}) {
    const active = checked || indeterminate;

    return (
        <button
            id={id}
            type="button"
            role="checkbox"
            aria-checked={indeterminate ? 'mixed' : checked}
            aria-label={ariaLabel}
            data-state={indeterminate ? 'indeterminate' : checked ? 'checked' : 'unchecked'}
            disabled={disabled}
            onClick={(e) => {
                e.stopPropagation();
                if (!disabled) onCheckedChange(!checked);
            }}
            className={cn(
                'relative inline-flex size-4 shrink-0 cursor-pointer items-center justify-center rounded-[4px] border outline-none',
                'transition-[background-color,border-color,box-shadow] duration-100 ease-out',
                'focus-visible:ring-[3px] focus-visible:ring-ring/40',
                'disabled:cursor-not-allowed disabled:opacity-50',
                active
                    ? 'border-primary bg-primary text-primary-foreground hover:bg-primary/90 disabled:hover:bg-primary'
                    : 'border-foreground/30 bg-background hover:border-foreground/55 disabled:hover:border-foreground/30',
                className,
            )}
        >
            <svg
                viewBox="0 0 16 16"
                fill="none"
                aria-hidden="true"
                className="pointer-events-none size-3 overflow-visible"
            >
                <path
                    d="M3.5 8.5 6.75 11.5 12.5 4.75"
                    stroke="currentColor"
                    strokeWidth="2.5"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                    pathLength={1}
                    strokeDasharray={1}
                    strokeDashoffset={checked && !indeterminate ? 0 : 1}
                    className="transition-[stroke-dashoffset] duration-200 ease-out"
                />
                <path
                    d="M4 8h8"
                    stroke="currentColor"
                    strokeWidth="2.5"
                    strokeLinecap="round"
                    pathLength={1}
                    strokeDasharray={1}
                    strokeDashoffset={indeterminate ? 0 : 1}
                    className="transition-[stroke-dashoffset] duration-150 ease-out"
                />
            </svg>
        </button>
    );
}
