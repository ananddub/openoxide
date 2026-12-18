import { Dialog as DialogPrimitive } from '@base-ui/react/dialog';
import {
    Activity,
    ChevronDown,
    LayoutGrid,
    List,
    MoreVertical,
    Network,
    Pencil,
    Search,
    Trash2,
    X,
    type LucideIcon,
} from 'lucide-react';
import { useCallback, useEffect, useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode } from 'react';
import { statusDotClass, testStatusLabel } from '../lib/connectionTest';
import { formatWhen, fullDate } from '../lib/deployment-format';
import { cn } from '../lib/utils';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from './ui/dropdown';
import { allOption, dotOption } from './shared/OptionIcons';
import { SearchSelect, type SearchSelectOption } from './ui/search-select';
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
        <div className="flex shrink-0 items-end justify-between gap-4 pb-1">
            <div className="min-w-0">
                <div className="flex min-w-0 items-center gap-2.5">
                    <h2 className="text-2xl font-semibold tracking-[-0.02em] text-foreground">{title}</h2>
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
        <div className="flex w-full shrink-0 flex-col items-stretch gap-2 sm:flex-row sm:items-center">
            <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">{children}</div>
            {action && <div className="flex shrink-0 flex-wrap items-center gap-2">{action}</div>}
        </div>
    );
}

const toolbarControl =
    'flex h-8 shrink-0 cursor-pointer items-center gap-[7px] rounded-lg border border-border bg-card pr-3 pl-2.5 text-[13px] font-medium tracking-[-0.01em] whitespace-nowrap transition-colors duration-150 hover:border-foreground/25 hover:bg-card hover:text-foreground focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring';

/** Titlebar button: leading icon, label, optional chevron when it opens a menu. */
export function ToolbarButton({
    icon: Icon,
    label,
    menu = false,
    active = false,
    tone = 'default',
    className,
    ...props
}: ComponentProps<'button'> & {
    icon?: LucideIcon;
    label?: ReactNode;
    menu?: boolean;
    active?: boolean;
    tone?: 'default' | 'destructive';
}) {
    const isDestructive = tone === 'destructive';

    return (
        <button
            type="button"
            {...props}
            className={cn(
                toolbarControl,
                isDestructive
                    ? 'border-destructive/30 bg-destructive/10 text-destructive hover:bg-destructive/15 hover:text-destructive'
                    : active
                      ? 'text-foreground'
                      : 'text-muted-foreground',
                !isDestructive && 'data-popup-open:text-foreground',
                className,
            )}
        >
            {Icon && (
                <Icon
                    className={cn('size-3.5 shrink-0', isDestructive ? 'text-destructive' : 'text-muted-foreground')}
                />
            )}
            {label}
            {menu && (
                <ChevronDown
                    className={cn('size-3.5 shrink-0', isDestructive ? 'text-destructive' : 'text-muted-foreground')}
                />
            )}
        </button>
    );
}

/** Toolbar search field: same 32px height, hairline border and 13px text as ToolbarButton. */
export function SearchInput({ className, ...props }: ComponentProps<'input'>) {
    return (
        <div className={cn('relative w-full', className)}>
            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <input
                type="search"
                {...props}
                className="flex h-8 w-full rounded-lg border border-border bg-card pr-3 pl-8 text-[13px] font-medium tracking-[-0.01em] text-foreground transition-colors duration-150 outline-none placeholder:text-muted-foreground hover:border-foreground/25 focus:border-foreground/30"
            />
        </div>
    );
}

/** Titlebar dropdown: the shared searchable SearchSelect popover, styled as a toolbar button. */
export function ToolbarMenu<T extends string>({
    icon: Icon,
    value,
    options,
    onChange,
    searchable,
    active = false,
    title,
}: {
    icon?: LucideIcon;
    value: T;
    options: ReadonlyArray<SearchSelectOption & { value: T }>;
    /** Defaults to searchable only when the list is long (see SearchSelect). */
    searchable?: boolean;
    onChange: (value: T) => void;
    active?: boolean;
    title: string;
}) {
    return (
        <SearchSelect
            variant="toolbar"
            searchable={searchable}
            aria-label={title}
            searchPlaceholder={`Search ${title.toLowerCase()}…`}
            triggerIcon={Icon && <Icon className="size-3.5" />}
            active={active}
            value={value}
            options={[...options]}
            onValueChange={(next) => onChange(next as T)}
        />
    );
}

/** Toolbar filter dropdown: searchable, same popover as every SearchSelect. The first option is the unfiltered one. */
export function FilterMenu<T extends string>({
    title,
    value,
    options,
    onChange,
    searchable,
}: {
    title: string;
    value: T;
    options: ReadonlyArray<SearchSelectOption & { value: T }>;
    /** Defaults to searchable only when the list is long (see SearchSelect). */
    searchable?: boolean;
    onChange: (value: T) => void;
}) {
    return (
        <SearchSelect
            variant="toolbar"
            searchable={searchable}
            aria-label={title}
            searchPlaceholder={`Search ${title.toLowerCase()}…`}
            active={value !== options[0].value}
            value={value}
            options={[...options]}
            onValueChange={(next) => onChange(next as T)}
        />
    );
}

export function ClearFilters({ onClick }: { onClick: () => void }) {
    return <ToolbarButton icon={X} label="Clear filters" onClick={onClick} />;
}

export const TEST_OPTIONS = [
    allOption('all', 'Any test result', Activity),
    dotOption('succeeded', 'Test passed', 'success'),
    dotOption('failed', 'Test failed', 'danger'),
    dotOption('untested', 'Not tested', 'muted'),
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
        <label className="flex h-8 min-w-[200px] flex-[1_1_240px] cursor-text items-center gap-2 rounded-lg border border-border bg-card px-2.5 focus-within:border-foreground/40">
            <Search className="size-3.5 shrink-0 text-muted-foreground" />
            <input
                ref={ref}
                data-page-search
                type="text"
                value={value}
                onChange={(e) => onChange(e.target.value)}
                onKeyDown={(e) => e.key === 'Escape' && onChange('')}
                placeholder={placeholder}
                aria-label={placeholder}
                className="h-full min-w-0 grow bg-transparent text-[13px] tracking-[-0.005em] text-foreground outline-none placeholder:text-muted-foreground"
            />
            {shortcut && (
                <kbd aria-hidden="true" className="shrink-0 text-[11px] text-muted-foreground select-none">
                    /
                </kbd>
            )}
        </label>
    );
}

export type ViewMode = 'grid' | 'list';
export type ArchitectureViewMode = ViewMode | 'architecture';

export function useViewMode<T extends ArchitectureViewMode = ViewMode>(
    key: string,
    defaultValue: NoInfer<T> = 'grid' as T,
    allowed: readonly NoInfer<T>[] = ['grid', 'list'] as T[],
): [T, (view: T) => void] {
    const storageKey = `openoxide.view.${key}`;
    const [view, setViewState] = useState<T>(defaultValue);

    useEffect(() => {
        try {
            const stored = window.localStorage.getItem(storageKey);
            if (stored && (allowed as readonly string[]).includes(stored)) setViewState(stored as T);
        } catch {
            // storage unavailable
        }
    }, [storageKey]);

    const setView = useCallback(
        (next: T) => {
            setViewState(next);
            try {
                window.localStorage.setItem(storageKey, next);
            } catch {
                // storage unavailable
            }
        },
        [storageKey],
    );

    return [view, setView];
}

/**
 * Segmented pill group with a sliding active indicator. Children must be buttons that set
 * `data-active="true"` when selected and sit above the pill (`relative z-10`).
 * The pill is measured from the active button so it resizes with variable-width labels.
 */
export function SlidingGroup({
    className,
    pillClassName = 'bg-muted',
    activeKey,
    children,
    ...props
}: ComponentProps<'div'> & { activeKey: string; pillClassName?: string }) {
    const ref = useRef<HTMLDivElement>(null);
    const [box, setBox] = useState<{ left: number; top: number; width: number; height: number } | null>(null);
    const [animate, setAnimate] = useState(false);

    useLayoutEffect(() => {
        const root = ref.current;
        if (!root) return;
        const measure = () => {
            const active = root.querySelector<HTMLElement>('[data-active="true"]');
            if (!active) return setBox(null);
            setBox({
                left: active.offsetLeft,
                top: active.offsetTop,
                width: active.offsetWidth,
                height: active.offsetHeight,
            });
        };
        measure();
        const observer = new ResizeObserver(measure);
        observer.observe(root);
        root.querySelectorAll('button').forEach((button) => observer.observe(button));
        return () => observer.disconnect();
    }, [activeKey, children]);

    useEffect(() => {
        if (box && !animate) {
            const frame = requestAnimationFrame(() => setAnimate(true));
            return () => cancelAnimationFrame(frame);
        }
    }, [box, animate]);

    return (
        <div ref={ref} className={cn('relative', className)} {...props}>
            {box && (
                <span
                    aria-hidden="true"
                    className={cn(
                        'pointer-events-none absolute rounded-md',
                        animate &&
                            'transition-[transform,width] duration-200 ease-[cubic-bezier(0.32,0.72,0,1)] motion-reduce:transition-none',
                        pillClassName,
                    )}
                    style={{
                        left: 0,
                        top: box.top,
                        height: box.height,
                        width: box.width,
                        transform: `translateX(${box.left}px)`,
                    }}
                />
            )}
            {children}
        </div>
    );
}

export function ViewToggle<T extends ArchitectureViewMode = ViewMode>({
    view,
    onChange,
    architecture = false,
}: {
    view: T;
    onChange: (view: T) => void;
    architecture?: boolean;
}) {
    const options = [
        { value: 'grid', label: 'Grid view', icon: LayoutGrid },
        { value: 'list', label: 'List view', icon: List },
        ...(architecture ? [{ value: 'architecture', label: 'Architecture view', icon: Network }] : []),
    ] as { value: ArchitectureViewMode; label: string; icon: typeof List }[];
    return (
        <SlidingGroup
            role="radiogroup"
            aria-label="View"
            activeKey={view}
            pillClassName="bg-card shadow-[0_1px_1.5px_rgba(0,0,0,0.12)]"
            className="flex h-8 shrink-0 items-center gap-0.5 rounded-lg border border-border bg-muted/50 p-0.5"
        >
            {options.map(({ value, label, icon: Icon }) => (
                <button
                    key={value}
                    type="button"
                    role="radio"
                    aria-checked={view === value}
                    data-active={view === value}
                    aria-label={label}
                    title={label}
                    onClick={() => onChange(value as T)}
                    className={cn(
                        'relative z-10 flex h-full cursor-pointer items-center rounded-md px-2 transition-colors duration-200 outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
                        view === value ? 'text-foreground' : 'text-muted-foreground hover:text-foreground',
                    )}
                >
                    <Icon className="size-3.5" />
                </button>
            ))}
        </SlidingGroup>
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
                'flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground transition-colors duration-150 group-hover:bg-foreground/[0.09]',
                className,
            )}
        >
            {children}
        </span>
    );
}

/** Grid-card surface; hover/focus styling lives in `.card-hover` (app.css). */
export const CARD_SURFACE =
    'card-hover group relative flex w-full min-w-0 flex-col overflow-hidden rounded-xl border border-border/70 bg-card/60';

/** Grid card — the row's counterpart. Compose with CardHeader, CardBody and CardFooter. */
export function ViewCard({ children, className }: { children: ReactNode; className?: string }) {
    return <div className={cn(CARD_SURFACE, className)}>{children}</div>;
}

/** Card header: tile/avatar, title + subtitle, and an optional trailing slot (usually CardMenu). */
export function CardHeader({
    icon,
    title,
    subtitle,
    children,
    className,
}: {
    icon?: ReactNode;
    title: ReactNode;
    subtitle?: ReactNode;
    children?: ReactNode;
    className?: string;
}) {
    return (
        <div className={cn('flex items-center justify-between gap-2.5 p-4 pb-2', className)}>
            <div className="flex min-w-0 flex-1 items-center gap-3">
                {icon}
                <div className="min-w-0">
                    <h2
                        title={typeof title === 'string' ? title : undefined}
                        className="truncate text-sm font-medium text-foreground"
                    >
                        {title}
                    </h2>
                    {subtitle && (
                        <p
                            title={typeof subtitle === 'string' ? subtitle : undefined}
                            className="mt-0.5 truncate text-xs text-muted-foreground"
                        >
                            {subtitle}
                        </p>
                    )}
                </div>
            </div>
            {children && (
                // size-7 triggers sit centred on the icon/title row; -mr-1.5 lines the dots' glyph up with the card's p-4 edge.
                <div className="-mr-1.5 flex shrink-0 items-center gap-1">{children}</div>
            )}
        </div>
    );
}

/** Card body: short description or mono metadata; grows so the footer sits at the bottom. */
export function CardBody({ children, className }: { children?: ReactNode; className?: string }) {
    return (
        <div
            title={typeof children === 'string' ? children : undefined}
            className={cn('min-w-0 flex-1 truncate px-4 pb-3 text-xs text-muted-foreground', className)}
        >
            {children}
        </div>
    );
}

/** Card footer strip: status/count on the left, relative timestamp on the right. */
export function CardFooter({
    children,
    at,
    emptyLabel,
    className,
}: {
    children?: ReactNode;
    at?: string | null;
    /** Shown in place of the timestamp when `at` is empty. */
    emptyLabel?: string;
    className?: string;
}) {
    return (
        <div
            className={cn(
                'flex min-w-0 items-center justify-between gap-2 whitespace-nowrap border-t border-border/60 bg-muted/20 px-4 transition-colors duration-150 group-hover:bg-muted/40 py-2 text-[11px] text-muted-foreground',
                className,
            )}
        >
            <div className="flex min-w-0 flex-1 flex-nowrap items-center gap-1.5 overflow-hidden whitespace-nowrap [&>*]:min-w-0">
                {children}
            </div>
            {at || !emptyLabel ? (
                <CardUpdated at={at} />
            ) : (
                <span className="ml-auto shrink-0 text-[11px] text-muted-foreground">{emptyLabel}</span>
            )}
        </div>
    );
}

/** Footer status: coloured dot plus the connection-test outcome. */
export function TestStatusLabel({ status }: { status: Parameters<typeof statusDotClass>[0] }) {
    return (
        <>
            <span aria-hidden className={cn('size-1.5 shrink-0 rounded-full', statusDotClass(status))} />
            <span className="truncate">{testStatusLabel(status)}</span>
        </>
    );
}

export function ViewGrid({ children }: { children: ReactNode }) {
    return (
        <div className="grid w-full grid-cols-[repeat(auto-fill,minmax(min(100%,16rem),1fr))] gap-4">{children}</div>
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
    typeToConfirm,
    tone = 'destructive',
}: {
    open: boolean;
    onClose: () => void;
    onConfirm: () => void;
    title: string;
    description: string;
    confirmLabel?: string;
    /** When set, the confirm button stays disabled until this exact text is typed. */
    typeToConfirm?: string;
    tone?: 'destructive' | 'default';
}) {
    const [typed, setTyped] = useState('');
    useEffect(() => {
        if (!open) setTyped('');
    }, [open]);
    const blocked = typeToConfirm !== undefined && typed.trim().toLowerCase() !== typeToConfirm.trim().toLowerCase();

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
                    {typeToConfirm !== undefined && (
                        <label className="mt-3 block space-y-1.5 text-xs text-muted-foreground">
                            <span>
                                Type <span className="font-mono text-foreground">{typeToConfirm}</span> to confirm
                            </span>
                            <input
                                value={typed}
                                onChange={(event) => setTyped(event.target.value)}
                                onKeyDown={(event) => {
                                    if (event.key === 'Enter' && !blocked) {
                                        event.preventDefault();
                                        onConfirm();
                                    }
                                }}
                                autoComplete="off"
                                autoCapitalize="off"
                                spellCheck={false}
                                className="h-8 w-full rounded-md border border-input bg-background px-2.5 font-mono text-xs text-foreground outline-none focus:border-foreground/40"
                            />
                        </label>
                    )}
                    <div className="mt-5 flex justify-end gap-2">
                        <DialogPrimitive.Close className="h-8 rounded-md border border-border px-3 text-xs font-medium text-foreground transition-colors hover:bg-secondary">
                            Cancel
                        </DialogPrimitive.Close>
                        <button
                            type="button"
                            disabled={blocked}
                            onClick={onConfirm}
                            className={cn(
                                'h-8 rounded-md px-3 text-xs font-medium transition-opacity hover:opacity-90 disabled:cursor-not-allowed disabled:opacity-50',
                                tone === 'destructive'
                                    ? 'bg-destructive text-destructive-foreground'
                                    : 'bg-primary text-primary-foreground',
                            )}
                        >
                            {confirmLabel}
                        </button>
                    </div>
                </DialogPrimitive.Popup>
            </DialogPrimitive.Portal>
        </DialogPrimitive.Root>
    );
}

/** 3-dot card menu. Edit/Delete are built in; `children` adds extra DropdownMenuItems between them; Edit is first, Delete last. */
export function CardMenu({
    label,
    onEdit,
    onDelete,
    children,
    className,
    row,
}: {
    label: string;
    onEdit?: () => void;
    onDelete?: () => void;
    children?: ReactNode;
    className?: string;
    /** Table-row variant: no card-header offset, right-aligned. */
    row?: boolean;
}) {
    return (
        <div
            className={cn('relative z-10 shrink-0', row ? 'ml-auto w-fit' : '', className)}
            onClick={(e) => e.stopPropagation()}
        >
            <DropdownMenu>
                <DropdownMenuTrigger
                    render={
                        <button
                            type="button"
                            aria-label={`${label} actions`}
                            className="flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors outline-none hover:bg-accent hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40"
                        >
                            <MoreVertical className="size-4" />
                        </button>
                    }
                />
                <DropdownMenuContent align="end" className="w-40">
                    {onEdit && (
                        <DropdownMenuItem onClick={onEdit} className="gap-2 text-xs">
                            <Pencil className="size-3.5" /> Edit
                        </DropdownMenuItem>
                    )}
                    {children}
                    {onDelete && (
                        <>
                            {(onEdit || children) && <DropdownMenuSeparator />}
                            <DropdownMenuItem onClick={onDelete} variant="destructive" className="gap-2 text-xs">
                                <Trash2 className="size-3.5" /> Delete
                            </DropdownMenuItem>
                        </>
                    )}
                </DropdownMenuContent>
            </DropdownMenu>
        </div>
    );
}

/** 3-dot menu for a table row's Actions cell; same items API as CardMenu. */
export function RowMenu(props: Omit<ComponentProps<typeof CardMenu>, 'row'>) {
    return <CardMenu {...props} row />;
}

/** Relative last-updated time, pinned bottom-right of a grid card. */
export function CardUpdated({ at, className }: { at?: string | null; className?: string }) {
    if (!at) return null;
    return (
        <time
            dateTime={at}
            title={`Updated ${fullDate(at)}`}
            className={cn('ml-auto shrink-0 text-[11px] text-muted-foreground', className)}
        >
            {formatWhen(at)}
        </time>
    );
}
