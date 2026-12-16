import { Combobox } from '@base-ui/react/combobox';
import { useState, type ReactNode } from 'react';
import { CheckIcon, ChevronDownIcon, SearchIcon } from 'lucide-react';
import { cn } from '../../lib/utils';

export type SearchSelectOption = {
    value: string;
    label: string;
    detail?: string;
    /** Render `detail` on the same row, right-aligned (e.g. a count), instead of under the label. */
    inlineDetail?: boolean;
    icon?: ReactNode;
    /** Row buttons shown in place of the check on hover; they close the list without selecting. */
    actions?: { label: string; icon: ReactNode; destructive?: boolean; onClick: () => void }[];
};

/** Rows mounted at once; the rest are reached by typing, so long lists stay fast. */
const LIMIT = 100;

const SEARCH_THRESHOLD = 6;

function matches(option: SearchSelectOption, query: string) {
    return `${option.label} ${option.detail ?? ''}`.toLowerCase().includes(query.trim().toLowerCase());
}

export function SearchSelect({
    options,
    value,
    onValueChange,
    placeholder = 'Select…',
    searchPlaceholder = 'Search…',
    id,
    className,
    disabled,
    variant = 'field',
    active = false,
    triggerIcon,
    searchable = options.length > SEARCH_THRESHOLD,
    'aria-label': ariaLabel,
}: {
    options: SearchSelectOption[];
    value: string;
    onValueChange: (value: string) => void;
    placeholder?: string;
    searchPlaceholder?: string;
    id?: string;
    className?: string;
    disabled?: boolean;
    /** `toolbar` matches ToolbarButton: compact pill for list toolbars. */
    variant?: 'field' | 'toolbar';
    active?: boolean;
    /** Toolbar only: leading icon shown while the selected option has none of its own. */
    triggerIcon?: ReactNode;
    /** Show the search box. Defaults to on only for lists longer than SEARCH_THRESHOLD options. */
    searchable?: boolean;
    'aria-label'?: string;
}) {
    const selected = options.find((o) => o.value === value) ?? null;
    const toolbar = variant === 'toolbar';
    const [open, setOpen] = useState(false);
    // Opening highlights the selected row, so only arrow keys (not highlight alone) reveal its actions.
    const [keyboardValue, setKeyboardValue] = useState<string | null>(null);

    return (
        <Combobox.Root
            items={options}
            open={open}
            onOpenChange={setOpen}
            onItemHighlighted={(option, { reason }) =>
                setKeyboardValue(reason === 'keyboard' ? (option?.value ?? null) : null)
            }
            value={selected}
            onValueChange={(option) => option && onValueChange(option.value)}
            filter={matches}
            limit={LIMIT}
            autoHighlight
            disabled={disabled}
        >
            <Combobox.Trigger
                id={id}
                disabled={disabled}
                aria-label={ariaLabel}
                className={cn(
                    toolbar
                        ? 'flex h-8 shrink-0 cursor-pointer items-center gap-[7px] rounded-lg border border-border bg-card pr-3 pl-2.5 text-[13px] font-medium tracking-[-0.01em] whitespace-nowrap transition-colors duration-150 outline-none select-none hover:border-foreground/25 hover:bg-card hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring data-popup-open:border-foreground/30 data-popup-open:bg-card data-popup-open:text-foreground disabled:cursor-not-allowed disabled:opacity-50'
                        : 'flex h-9 w-full cursor-pointer items-center justify-between gap-2 rounded-md border border-input bg-card px-3 text-xs text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none select-none disabled:cursor-not-allowed disabled:opacity-50 focus-visible:border-foreground/40 focus-visible:ring-2 focus-visible:ring-ring/30',
                    toolbar && (active ? 'text-foreground' : 'text-muted-foreground'),
                    className,
                )}
            >
                {toolbar ? (
                    <>
                        {(selected?.icon ?? triggerIcon) && (
                            <span className="flex shrink-0 text-muted-foreground [&_svg:not([class*=size-])]:size-4">
                                {selected?.icon ?? triggerIcon}
                            </span>
                        )}
                        <span className="max-w-48 truncate">{selected?.label ?? placeholder}</span>
                        <ChevronDownIcon className="size-3.5 shrink-0 text-muted-foreground" />
                    </>
                ) : (
                    <>
                        <span className="flex min-w-0 items-center gap-2">
                            {selected?.icon && (
                                <span className="flex shrink-0 [&_svg:not([class*=size-])]:size-4">
                                    {selected.icon}
                                </span>
                            )}
                            <span className={cn('truncate', !selected && 'text-muted-foreground')}>
                                {selected?.label ?? placeholder}
                            </span>
                        </span>
                        <ChevronDownIcon className="size-4 shrink-0 text-muted-foreground opacity-70" />
                    </>
                )}
            </Combobox.Trigger>
            <Combobox.Portal>
                <Combobox.Positioner align="start" sideOffset={4} className="isolate z-50 outline-none">
                    <Combobox.Popup className="popup-motion flex max-h-[min(20rem,var(--available-height))] w-(--anchor-width) min-w-56 flex-col overflow-hidden rounded-xl border border-border/80 bg-popover text-popover-foreground shadow-[0_0_0_0.5px_rgba(0,0,0,0.04),0_2px_4px_-1px_rgba(0,0,0,0.05),0_12px_28px_-6px_rgba(0,0,0,0.14)] outline-none">
                        {searchable ? (
                            <div className="flex items-center gap-2 border-b border-border/60 px-3">
                                <SearchIcon className="size-4 shrink-0 text-muted-foreground/70" />
                                <Combobox.Input
                                    placeholder={searchPlaceholder}
                                    className="h-10 w-full bg-transparent text-[13px] outline-none placeholder:text-muted-foreground"
                                />
                            </div>
                        ) : (
                            <Combobox.Input aria-label={ariaLabel ?? placeholder} className="sr-only" />
                        )}
                        <Combobox.Empty>
                            <p className="px-3 py-6 text-center text-[13px] text-muted-foreground">
                                {options.length ? 'No matches.' : 'Nothing to select yet.'}
                            </p>
                        </Combobox.Empty>
                        <Combobox.List className="flex min-h-0 flex-col gap-px overflow-y-auto p-1 data-empty:p-0">
                            {(option: SearchSelectOption) => {
                                const inline = Boolean(option.detail && option.inlineDetail);
                                return (
                                    <Combobox.Item
                                        key={option.value}
                                        value={option}
                                        data-keyboard={option.value === keyboardValue || undefined}
                                        className={cn(
                                            'group/option relative flex cursor-pointer items-center rounded-lg py-1.5 pl-2.5 text-[13px] transition-colors outline-none select-none data-highlighted:bg-accent/70 data-selected:font-medium data-highlighted:text-accent-foreground',
                                            inline && !option.actions ? 'pr-2.5' : 'pr-8',
                                            (option.actions?.length ?? 0) > 1 &&
                                                'hover:pr-16 has-focus-visible:pr-16 data-keyboard:pr-16 pointer-coarse:pr-16',
                                        )}
                                    >
                                        {option.icon && (
                                            <span className="mr-2 flex shrink-0 [&_svg:not([class*=size-])]:size-4">
                                                {option.icon}
                                            </span>
                                        )}
                                        <span className="flex min-w-0 flex-1 flex-col">
                                            <span className="truncate">{option.label}</span>
                                            {option.detail && !option.inlineDetail && (
                                                <span className="truncate text-[11px] text-muted-foreground">
                                                    {option.detail}
                                                </span>
                                            )}
                                        </span>
                                        {inline && (
                                            <Combobox.ItemIndicator className="ml-2 shrink-0">
                                                <CheckIcon className="size-4" />
                                            </Combobox.ItemIndicator>
                                        )}
                                        {option.detail && option.inlineDetail && (
                                            <span className="ml-3 shrink-0 text-right text-[11px] text-muted-foreground tabular-nums">
                                                {option.detail}
                                            </span>
                                        )}
                                        {!inline && (
                                            <Combobox.ItemIndicator
                                                className={cn(
                                                    'absolute right-2',
                                                    option.actions?.length &&
                                                        'transition-opacity group-hover/option:opacity-0 group-has-focus-visible/option:opacity-0 group-data-keyboard/option:opacity-0 pointer-coarse:opacity-0',
                                                )}
                                            >
                                                <CheckIcon className="size-4" />
                                            </Combobox.ItemIndicator>
                                        )}
                                        {option.actions && (
                                            <span className="pointer-events-none absolute inset-y-0 right-1 flex items-center opacity-0 transition-opacity group-hover/option:pointer-events-auto group-hover/option:opacity-100 group-has-focus-visible/option:pointer-events-auto group-has-focus-visible/option:opacity-100 group-data-keyboard/option:pointer-events-auto group-data-keyboard/option:opacity-100 pointer-coarse:pointer-events-auto pointer-coarse:opacity-100">
                                                {option.actions.map((action) => (
                                                    <button
                                                        key={action.label}
                                                        type="button"
                                                        aria-label={action.label}
                                                        title={action.label}
                                                        className={cn(
                                                            'flex size-6 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors focus-visible:outline-2 focus-visible:outline-ring',
                                                            action.destructive
                                                                ? 'hover:bg-red-500/10 hover:text-red-600 dark:hover:text-red-400'
                                                                : 'hover:bg-foreground/[0.08] hover:text-foreground',
                                                        )}
                                                        onMouseUp={(e) => e.stopPropagation()}
                                                        onKeyDown={(e) => e.stopPropagation()}
                                                        onClick={(e) => {
                                                            e.stopPropagation();
                                                            setOpen(false);
                                                            // Let the list paint closed before a blocking confirm().
                                                            requestAnimationFrame(() => setTimeout(action.onClick));
                                                        }}
                                                    >
                                                        {action.icon}
                                                    </button>
                                                ))}
                                            </span>
                                        )}
                                    </Combobox.Item>
                                );
                            }}
                        </Combobox.List>
                        {options.length > LIMIT && (
                            <p className="border-t border-border/60 px-3 py-1.5 text-[11px] text-muted-foreground">
                                Shows up to {LIMIT} at a time. Type to search all {options.length}.
                            </p>
                        )}
                    </Combobox.Popup>
                </Combobox.Positioner>
            </Combobox.Portal>
        </Combobox.Root>
    );
}
