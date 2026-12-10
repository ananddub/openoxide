import { Dialog as DialogPrimitive } from '@base-ui/react/dialog';
import { Check, ChevronDown, LayoutGrid, List, Search, X, type LucideIcon } from 'lucide-react';
import { useEffect, useRef, type ComponentProps, type ReactNode } from 'react';
import { cn } from '../lib/utils';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from './ui/dropdown';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from './ui/sheet';

export function SectionHeader({
    title,
    description,
    action,
    children,
}: {
    title: ReactNode;
    description?: ReactNode;
    action?: ReactNode;
    children?: ReactNode;
}) {
    return (
        <div className="-mx-4 flex shrink-0 items-end justify-between gap-4 border-b border-border px-4 pb-4">
            <div className="min-w-0">
                <div className="flex min-w-0 items-center gap-2.5">
                    <h3 className="text-2xl font-semibold tracking-[-0.02em] text-foreground">{title}</h3>
                    {children}
                </div>
                {description && <p className="mt-1 text-xs text-muted-foreground">{description}</p>}
            </div>
            {action && <div className="flex shrink-0 items-center gap-2">{action}</div>}
        </div>
    );
}

export function Toolbar({ children, action }: { children?: ReactNode; action?: ReactNode }) {
    return (
        <div className="flex w-full shrink-0 flex-col items-stretch gap-2 sm:min-h-10 sm:flex-row sm:items-center">
            <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">{children}</div>
            {action && <div className="flex shrink-0 flex-wrap items-center gap-2">{action}</div>}
        </div>
    );
}

const toolbarControl =
    'flex h-8 shrink-0 cursor-pointer items-center gap-[7px] rounded-lg border-[0.5px] border-border bg-card pr-3 pl-2.5 text-[13px] font-medium tracking-[-0.01em] whitespace-nowrap transition-colors duration-150 hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

/** Titlebar button: leading icon, label, optional chevron when it opens a menu. */
export function ToolbarButton({
    icon: Icon,
    label,
    menu = false,
    active = false,
    className,
    ...props
}: ComponentProps<'button'> & { icon?: LucideIcon; label?: ReactNode; menu?: boolean; active?: boolean }) {
    return (
        <button
            type="button"
            {...props}
            className={cn(
                toolbarControl,
                active ? 'text-foreground' : 'text-muted-foreground',
                'data-popup-open:text-foreground',
                className,
            )}
        >
            {Icon && <Icon className="size-3.5 shrink-0 text-muted-foreground" />}
            {label}
            {menu && <ChevronDown className="size-3.5 shrink-0 text-muted-foreground" />}
        </button>
    );
}

/** Titlebar dropdown: icon + current value, menu of choices with a check on the selected one. */
export function ToolbarMenu<T extends string>({
    icon,
    label,
    value,
    options,
    onChange,
    active = false,
    title,
}: {
    icon?: LucideIcon;
    label: ReactNode;
    value: T;
    options: ReadonlyArray<{ value: T; label: ReactNode }>;
    onChange: (value: T) => void;
    active?: boolean;
    title?: string;
}) {
    return (
        <DropdownMenu>
            <DropdownMenuTrigger render={<ToolbarButton icon={icon} label={label} menu active={active} />} />
            <DropdownMenuContent align="start" className="min-w-44">
                {title && <div className="px-2 py-1 text-[11.5px] font-medium text-muted-foreground">{title}</div>}
                {options.map((option) => (
                    <DropdownMenuItem key={option.value} onClick={() => onChange(option.value)}>
                        {option.label}
                        {option.value === value && <Check className="ml-auto size-3.5" />}
                    </DropdownMenuItem>
                ))}
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

/** Toolbar filter dropdown. The first option is the unfiltered one. */
export function FilterMenu<T extends string>({
    title,
    value,
    options,
    onChange,
}: {
    title: string;
    value: T;
    options: ReadonlyArray<{ value: T; label: string }>;
    onChange: (value: T) => void;
}) {
    return (
        <ToolbarMenu
            title={title}
            active={value !== options[0].value}
            label={options.find((option) => option.value === value)?.label ?? options[0].label}
            value={value}
            options={options}
            onChange={onChange}
        />
    );
}

export function ClearFilters({ onClick }: { onClick: () => void }) {
    return <ToolbarButton icon={X} label="Clear filters" onClick={onClick} />;
}

export const TEST_OPTIONS = [
    { value: 'all', label: 'Any test result' },
    { value: 'succeeded', label: 'Test passed' },
    { value: 'failed', label: 'Test failed' },
    { value: 'untested', label: 'Not tested' },
];

export function testOutcome(status?: string | null): string {
    return status === 'succeeded' || status === 'failed' ? status : 'untested';
}

export function ToolbarSearch({
    value,
    onChange,
    placeholder = 'Search...',
    shortcut = true,
}: {
    value: string;
    onChange: (value: string) => void;
    placeholder?: string;
    shortcut?: boolean;
}) {
    const ref = useRef<HTMLInputElement>(null);

    useEffect(() => {
        if (!shortcut) return;
        const onKeyDown = (event: KeyboardEvent) => {
            if (event.key !== '/' || event.metaKey || event.ctrlKey || event.altKey) return;
            const el = document.activeElement as HTMLElement | null;
            if (el && (['INPUT', 'TEXTAREA', 'SELECT'].includes(el.tagName) || el.isContentEditable)) return;
            event.preventDefault();
            ref.current?.focus();
        };
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    }, [shortcut]);

    return (
        <label className="flex h-8 w-full min-w-[220px] flex-1 cursor-text items-center gap-2 rounded-lg border-[0.5px] border-border bg-card px-2.5 focus-within:border-foreground/40">
            <Search className="size-3.5 shrink-0 text-muted-foreground" />
            <input
                ref={ref}
                type="text"
                value={value}
                onChange={(e) => onChange(e.target.value)}
                onKeyDown={(e) => e.key === 'Escape' && onChange('')}
                placeholder={placeholder}
                aria-label={placeholder}
                className="h-full min-w-0 grow bg-transparent text-[13px] tracking-[-0.005em] text-foreground outline-none placeholder:text-muted-foreground/70"
            />
            {shortcut && (
                <kbd
                    aria-hidden="true"
                    className="flex size-[18px] shrink-0 items-center justify-center rounded border-[0.5px] border-border text-[11px] text-muted-foreground"
                >
                    /
                </kbd>
            )}
        </label>
    );
}

export function ViewToggle({ view, onChange }: { view: 'grid' | 'list'; onChange: (view: 'grid' | 'list') => void }) {
    const options = [
        { value: 'grid', label: 'Grid view', icon: LayoutGrid },
        { value: 'list', label: 'List view', icon: List },
    ] as const;
    return (
        <div
            role="radiogroup"
            aria-label="View"
            className="flex h-8 shrink-0 items-center gap-0.5 rounded-lg border-[0.5px] border-border bg-muted/50 p-0.5"
        >
            {options.map(({ value, label, icon: Icon }) => (
                <button
                    key={value}
                    type="button"
                    role="radio"
                    aria-checked={view === value}
                    aria-label={label}
                    title={label}
                    onClick={() => onChange(value)}
                    className={cn(
                        'flex h-6 cursor-pointer items-center rounded-md px-2 transition-colors',
                        view === value
                            ? 'bg-card text-foreground shadow-[0_1px_1.5px_rgba(0,0,0,0.12)]'
                            : 'text-muted-foreground hover:text-foreground',
                    )}
                >
                    <Icon className="size-3.5" />
                </button>
            ))}
        </div>
    );
}

export function ListRegion({ children }: { children: ReactNode }) {
    return (
        <div data-slot="list-region" className="flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto">
            {children}
        </div>
    );
}

export function ListCard({
    children,
    className,
    bleed = true,
}: {
    children: ReactNode;
    className?: string;
    /** Off for form-style cards that are not lists, so they stay padded instead of running edge to edge. */
    bleed?: boolean;
}) {
    return (
        <div
            data-slot={bleed ? 'list-card' : undefined}
            className={cn(
                'w-full divide-y divide-border/60 overflow-hidden rounded-xl border border-border bg-card',
                className,
            )}
        >
            {children}
        </div>
    );
}

/** Row inside a ListCard: tile, primary + secondary text, actions revealed on hover. */
export function ListRow({
    icon,
    title,
    subtitle,
    badges,
    children,
    className,
}: {
    icon?: ReactNode;
    title: ReactNode;
    subtitle?: ReactNode;
    badges?: ReactNode;
    children?: ReactNode;
    className?: string;
}) {
    return (
        <div
            className={cn(
                'group flex w-full items-center gap-3.5 px-4 py-3 text-start transition-colors hover:bg-accent/30',
                className,
            )}
        >
            {icon}
            <div className="min-w-0 flex-1">
                <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="truncate text-sm font-medium text-foreground">{title}</span>
                    {badges}
                </div>
                {subtitle && <p className="mt-0.5 truncate text-xs text-muted-foreground">{subtitle}</p>}
            </div>
            {children && (
                <div className="flex shrink-0 items-center gap-1.5 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
                    {children}
                </div>
            )}
        </div>
    );
}

/** Icon tile for a row — fill, never a frame. */
export function RowTile({ children, className }: { children: ReactNode; className?: string }) {
    return (
        <span
            className={cn(
                'flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground',
                className,
            )}
        >
            {children}
        </span>
    );
}

/** Grid card — the row's counterpart. */
export function ViewCard({ children, className }: { children: ReactNode; className?: string }) {
    return (
        <div
            className={cn(
                'group flex min-h-[124px] flex-col justify-between gap-3.5 rounded-lg border border-border bg-card p-4 transition-colors hover:bg-accent/30',
                className,
            )}
        >
            {children}
        </div>
    );
}

export function ViewGrid({ children }: { children: ReactNode }) {
    return (
        <div className="grid w-full grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5">
            {children}
        </div>
    );
}

export function RightSheet({
    open,
    onClose,
    title,
    description,
    children,
}: {
    open: boolean;
    onClose: () => void;
    title: string;
    description?: string;
    children: ReactNode;
}) {
    return (
        <Sheet open={open} onOpenChange={(next) => !next && onClose()}>
            <SheetContent side="right" className="w-full sm:max-w-lg">
                <SheetHeader className="border-b border-border px-6 py-4">
                    <SheetTitle>{title}</SheetTitle>
                    {description && <SheetDescription>{description}</SheetDescription>}
                </SheetHeader>
                <div className="flex-1 overflow-y-auto p-6">{children}</div>
            </SheetContent>
        </Sheet>
    );
}

export function ConfirmDialog({
    open,
    onClose,
    onConfirm,
    title,
    description,
    confirmLabel = 'Delete',
}: {
    open: boolean;
    onClose: () => void;
    onConfirm: () => void;
    title: string;
    description: string;
    confirmLabel?: string;
}) {
    return (
        <DialogPrimitive.Root open={open} onOpenChange={(next) => !next && onClose()}>
            <DialogPrimitive.Portal>
                <DialogPrimitive.Backdrop className="fixed inset-0 z-50 bg-black/60 backdrop-blur-[1px]" />
                <DialogPrimitive.Popup className="fixed top-1/2 left-1/2 z-50 w-[calc(100%-2rem)] max-w-sm -translate-x-1/2 -translate-y-1/2 rounded-xl border border-border bg-card p-6 shadow-2xl">
                    <DialogPrimitive.Title className="text-base font-semibold text-foreground">
                        {title}
                    </DialogPrimitive.Title>
                    <DialogPrimitive.Description className="mt-1.5 text-xs leading-relaxed text-muted-foreground">
                        {description}
                    </DialogPrimitive.Description>
                    <div className="mt-5 flex justify-end gap-2">
                        <DialogPrimitive.Close className="h-8 rounded-md border border-border px-3 text-xs font-medium text-foreground transition-colors hover:bg-secondary">
                            Cancel
                        </DialogPrimitive.Close>
                        <button
                            type="button"
                            onClick={onConfirm}
                            className="h-8 rounded-md bg-destructive px-3 text-xs font-medium text-destructive-foreground transition-opacity hover:opacity-90"
                        >
                            {confirmLabel}
                        </button>
                    </div>
                </DialogPrimitive.Popup>
            </DialogPrimitive.Portal>
        </DialogPrimitive.Root>
    );
}
