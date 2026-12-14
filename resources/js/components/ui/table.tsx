import {
    Activity,
    ArrowDown,
    ArrowUp,
    ArrowUpDown,
    AtSign,
    Boxes,
    Calendar,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Clock,
    Cloud,
    Cpu,
    FileText,
    Fingerprint,
    FolderGit2,
    FolderOpen,
    GitCommitHorizontal,
    Globe,
    HardDrive,
    Hash,
    KeyRound,
    Layers,
    ListTree,
    type LucideIcon,
    MemoryStick,
    Monitor,
    Network,
    Palette,
    Plug,
    Route,
    Rocket,
    Send,
    Server,
    ShieldCheck,
    SlidersHorizontal,
    Tag,
    Tags,
    Target,
    Terminal,
    Timer,
    Type,
    User,
    Zap,
} from 'lucide-react';
import {
    Children,
    type ComponentProps,
    createContext,
    type PointerEvent,
    type ReactNode,
    useContext,
    useEffect,
    useLayoutEffect,
    useMemo,
    useRef,
    useState,
} from 'react';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from './dropdown';

const cx = (...parts: Array<string | false | null | undefined>) => parts.filter(Boolean).join(' ');

export const PAGE_SIZES = [15, 25, 50, 100] as const;

export function usePagination<T>(items: readonly T[], storageKey: string, defaultSize: number = PAGE_SIZES[0]) {
    const [page, setPage] = useState(1);
    const [pageSize, setPageSizeState] = useState<number>(() => {
        if (typeof window === 'undefined') return defaultSize;
        try {
            const raw = Number(window.localStorage.getItem(`page-size:${storageKey}`));
            return (PAGE_SIZES as readonly number[]).includes(raw) ? raw : defaultSize;
        } catch {
            return defaultSize;
        }
    });

    const total = items.length;
    const totalPages = Math.max(1, Math.ceil(total / pageSize));
    const safePage = Math.min(page, totalPages);

    useEffect(() => {
        if (page > totalPages) {
            setPage(totalPages);
        }
    }, [page, totalPages]);

    const setPageSize = (size: number) => {
        setPageSizeState(size);
        setPage(1);
        try {
            window.localStorage.setItem(`page-size:${storageKey}`, String(size));
        } catch {
            // Private windows can refuse storage; the size still holds for this visit.
        }
    };

    const startIndex = (safePage - 1) * pageSize;
    const paged = useMemo(() => items.slice(startIndex, startIndex + pageSize), [items, startIndex, pageSize]);

    return {
        page: safePage,
        setPage,
        pageSize,
        setPageSize,
        total,
        totalPages,
        startIndex,
        paged,
    };
}

function getPageNumbers(current: number, totalPages: number): Array<number | 'ellipsis-start' | 'ellipsis-end'> {
    if (totalPages <= 7) {
        return Array.from({ length: totalPages }, (_, i) => i + 1);
    }

    const pages: Array<number | 'ellipsis-start' | 'ellipsis-end'> = [1];
    const start = Math.max(2, current - 1);
    const end = Math.min(totalPages - 1, current + 1);

    if (start > 2) pages.push('ellipsis-start');
    for (let p = start; p <= end; p++) pages.push(p);
    if (end < totalPages - 1) pages.push('ellipsis-end');
    pages.push(totalPages);

    return pages;
}

const HEADER_ICONS: Record<string, LucideIcon> = {
    name: Type,
    server: Server,
    service: Boxes,
    services: Boxes,
    project: FolderGit2,
    projects: FolderGit2,
    type: Layers,
    kind: Layers,
    category: Layers,
    status: Activity,
    state: Activity,
    system: Monitor,
    os: Monitor,
    cpu: Cpu,
    memory: MemoryStick,
    ram: MemoryStick,
    'last updated': Clock,
    updated: Clock,
    created: Calendar,
    added: Calendar,
    started: Calendar,
    when: Calendar,
    'last run': Clock,
    'last synced': Clock,
    duration: Timer,
    ttl: Timer,
    schedule: Calendar,
    cron: Calendar,
    domain: Globe,
    host: Globe,
    url: Globe,
    proxy: Network,
    routing: Route,
    provider: Cloud,
    user: User,
    username: User,
    actor: User,
    account: User,
    from: AtSign,
    port: Plug,
    path: FolderOpen,
    mount: FolderOpen,
    'volume → prefix': HardDrive,
    region: Globe,
    bucket: HardDrive,
    key: KeyRound,
    'private key': KeyRound,
    'public key': KeyRound,
    fingerprint: Fingerprint,
    certificate: ShieldCheck,
    tag: Tag,
    tags: Tags,
    color: Palette,
    target: Target,
    command: Terminal,
    script: Terminal,
    event: Zap,
    action: Zap,
    actions: SlidersHorizontal,
    channel: Send,
    content: FileText,
    description: FileText,
    commit: GitCommitHorizontal,
    deployment: Rocket,
    reference: Hash,
    resource: Layers,
    records: ListTree,
    zone: Network,
    zones: Network,
};

function headerIcon(children: ReactNode): ReactNode {
    if (typeof children !== 'string') return null;
    const Icon = HEADER_ICONS[children.trim().toLowerCase()];
    return Icon ? <Icon aria-hidden className="size-3.5 shrink-0 text-muted-foreground/75" /> : null;
}

type ColumnWidths = Record<number, number>;

interface ColumnContext {
    widths: ColumnWidths;
    customized: boolean;
    freeze: (measured: number[]) => void;
    resize: (index: number, width: number) => void;
    reset: (index: number) => void;
    hover: (index: number | null) => void;
    drag: (index: number | null) => void;
}

const ColumnsContext = createContext<ColumnContext | null>(null);

const MIN_COLUMN_WIDTH = 80;

function readWidths(storageKey?: string): ColumnWidths {
    if (!storageKey || typeof window === 'undefined') return {};
    try {
        const parsed = JSON.parse(window.localStorage.getItem(`table-columns:v3:${storageKey}`) ?? '{}');
        return parsed && typeof parsed === 'object' ? (parsed as ColumnWidths) : {};
    } catch {
        return {};
    }
}

/** Framed (rounded, bordered) shell inside the page gutter, like the panel's DashTable + resizable fixed-layout table. Pass `storageKey` to remember column widths. */
export function DataTable({
    head,
    children,
    footer,
    className,
    storageKey,
}: {
    head?: ReactNode;
    children: ReactNode;
    footer?: ReactNode;
    className?: string;
    storageKey?: string;
}) {
    const [widths, setWidths] = useState<ColumnWidths>(() => readWidths(storageKey));
    const customized = Object.keys(widths).length > 0;

    useEffect(() => {
        if (!storageKey) return;
        try {
            const key = `table-columns:v3:${storageKey}`;
            if (customized) window.localStorage.setItem(key, JSON.stringify(widths));
            else window.localStorage.removeItem(key);
        } catch {
            // Storage can be unavailable; widths still hold for this visit.
        }
    }, [storageKey, widths, customized]);

    const [hovered, setHovered] = useState<number | null>(null);
    const [dragged, setDragged] = useState<number | null>(null);
    const guided = dragged ?? hovered;
    const rootRef = useRef<HTMLDivElement>(null);
    const headScrollRef = useRef<HTMLDivElement>(null);
    const headTableRef = useRef<HTMLTableElement>(null);
    const bodyScrollRef = useRef<HTMLDivElement>(null);
    const bodyTableRef = useRef<HTMLTableElement>(null);
    const guideRef = useRef<HTMLSpanElement>(null);
    const [gutter, setGutter] = useState(0);
    const [columnSizes, setColumnSizes] = useState<number[]>([]);

    // Written straight to the DOM: the edge is only known after the new widths are laid out.
    const placeGuide = () => {
        const guide = guideRef.current;
        const root = rootRef.current;
        const headScroll = headScrollRef.current;
        const body = bodyScrollRef.current;
        const bodyTable = bodyTableRef.current;
        const cell = guided === null ? undefined : headTableRef.current?.tHead?.rows[0]?.cells[guided];
        if (!guide || !root || !headScroll || !body || !bodyTable || !cell) return;
        const frame = root.getBoundingClientRect();
        const view = headScroll.getBoundingClientRect();
        const edge = cell.getBoundingClientRect().right;
        const bottom = Math.min(
            bodyTable.getBoundingClientRect().bottom,
            body.getBoundingClientRect().top + body.clientHeight,
        );
        guide.style.left = `${edge - frame.left - root.clientLeft - 1}px`;
        guide.style.height = `${bottom - frame.top - root.clientTop}px`;
        guide.hidden = edge < view.left || edge > view.left + headScroll.clientWidth;
    };
    useLayoutEffect(placeGuide);

    // The header lives above the vertical scroller, so its scrollbar starts below the labels. The header
    // follows the body horizontally, and its columns are copied to the body through a <colgroup>.
    const syncBody = () => {
        const body = bodyScrollRef.current;
        const head = headScrollRef.current;
        if (body && head) head.scrollLeft = body.scrollLeft;
    };
    const measure = () => {
        const body = bodyScrollRef.current;
        const row = headTableRef.current?.tHead?.rows[0];
        if (!body) return;
        const nextGutter = body.offsetWidth - body.clientWidth;
        setGutter((prev) => (prev === nextGutter ? prev : nextGutter));
        if (!row) return;
        const sizes = Array.from(row.cells)
            .map((cell) => cell.getBoundingClientRect().width)
            .filter((w) => w > 0);
        setColumnSizes((prev) =>
            prev.length === sizes.length && prev.every((w, i) => Math.abs(w - sizes[i]) < 0.01) ? prev : sizes,
        );
        syncBody();
    };
    useLayoutEffect(measure);
    useLayoutEffect(() => {
        const observer = new ResizeObserver(measure);
        [bodyScrollRef.current, bodyTableRef.current, headTableRef.current].forEach((el) => el && observer.observe(el));
        return () => observer.disconnect();
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [head]);

    const context = useMemo<ColumnContext>(
        () => ({
            widths,
            customized,
            // Pin every visible column but the last, which absorbs the slack: otherwise the browser
            // spreads spare width over all columns and the dragged edge drifts from the cursor.
            freeze: (measured) =>
                setWidths((prev) => {
                    const next = { ...prev };
                    measured.slice(0, -1).forEach((w, i) => {
                        if (w > 0) next[i] = w;
                    });
                    return next;
                }),
            resize: (index, width) => setWidths((prev) => ({ ...prev, [index]: width })),
            reset: (index) =>
                setWidths((prev) => {
                    const next = { ...prev };
                    delete next[index];
                    return next;
                }),
            hover: setHovered,
            drag: setDragged,
        }),
        [widths, customized],
    );

    const total = Object.values(widths).reduce((sum, w) => sum + w, 0);
    const tableMin = Math.max(customized ? total + MIN_COLUMN_WIDTH : 0, 640);
    const tableClass = 'w-full table-fixed border-separate border-spacing-0 text-left';

    return (
        <div
            ref={rootRef}
            data-slot="data-table"
            className={cx(
                'relative flex min-h-0 w-full min-w-0 flex-1 flex-col justify-between overflow-hidden rounded-xl border border-border/70 bg-card/40',
                className,
            )}
        >
            <ColumnsContext.Provider value={context}>
                {head && (
                    <div className="flex shrink-0">
                        <div ref={headScrollRef} className="min-w-0 flex-1 overflow-hidden">
                            <table ref={headTableRef} style={{ minWidth: tableMin }} className={tableClass}>
                                <thead>
                                    <tr>{head}</tr>
                                </thead>
                            </table>
                        </div>
                        {gutter > 0 && (
                            <div
                                aria-hidden
                                style={{ width: gutter }}
                                className="h-9 shrink-0 border-b-[0.5px] border-(--table-edge) bg-[color-mix(in_srgb,var(--foreground)_3%,var(--background))]"
                            />
                        )}
                    </div>
                )}
                <div
                    ref={bodyScrollRef}
                    onScroll={() => {
                        syncBody();
                        placeGuide();
                    }}
                    className="min-h-0 w-full min-w-0 flex-1 overflow-auto"
                >
                    <table ref={bodyTableRef} style={{ minWidth: tableMin }} className={tableClass}>
                        {head && (
                            <colgroup>
                                {columnSizes.map((w, i) => (
                                    <col key={i} style={{ width: w }} />
                                ))}
                            </colgroup>
                        )}
                        <tbody>{children}</tbody>
                    </table>
                </div>
            </ColumnsContext.Provider>
            {guided !== null && (
                <span
                    ref={guideRef}
                    aria-hidden
                    data-slot="column-guide"
                    className={cx(
                        'pointer-events-none absolute top-0 z-20 w-0.5',
                        dragged === null ? 'bg-primary/60' : 'bg-primary',
                    )}
                />
            )}
            {customized && (
                <button
                    type="button"
                    onClick={() => setWidths({})}
                    className="absolute right-3 bottom-3 z-20 cursor-pointer rounded-md border border-border bg-background/90 px-2 py-1 text-[11px] font-medium text-muted-foreground shadow-sm backdrop-blur transition-colors hover:bg-accent hover:text-foreground"
                    style={{ bottom: footer ? 56 : 12 }}
                >
                    Reset columns
                </button>
            )}
            {footer}
        </div>
    );
}

export function Th({
    children,
    first,
    align,
    width,
    minWidth,
    className,
    icon,
    sorted,
    onSort,
}: {
    children?: ReactNode;
    /** The direction this column is sorted in, if it is the sorted one. */
    sorted?: 'asc' | 'desc';
    /** Makes the label a sort toggle. */
    onSort?: () => void;
    /** Overrides the icon inferred from the label. */
    icon?: ReactNode;
    first?: boolean;
    align?: 'right';
    width?: number;
    minWidth?: number;
    className?: string;
}) {
    const columns = useContext(ColumnsContext);
    const ref = useRef<HTMLTableCellElement>(null);

    const [index, setIndex] = useState(-1);
    const [last, setLast] = useState(false);
    useLayoutEffect(() => {
        if (!ref.current) return;
        setIndex(ref.current.cellIndex);
        setLast(!ref.current.nextElementSibling);
    });

    const current = index >= 0 ? columns?.widths[index] : undefined;
    const effective = last && columns?.customized ? undefined : (current ?? width);
    const effectiveMinWidth = minWidth ?? (width !== undefined ? Math.min(MIN_COLUMN_WIDTH, width) : MIN_COLUMN_WIDTH);
    const isActions = typeof children === 'string' && children.trim().toLowerCase() === 'actions';
    const SortIcon = sorted === 'asc' ? ArrowUp : sorted === 'desc' ? ArrowDown : ArrowUpDown;

    const startResize = (event: PointerEvent<HTMLSpanElement>) => {
        const th = ref.current;
        if (!th || !columns || event.button !== 0) return;
        event.preventDefault();
        event.stopPropagation();
        const target = event.currentTarget;
        target.setPointerCapture(event.pointerId);

        const cells = Array.from(th.parentElement?.children ?? []) as HTMLElement[];
        const measured = cells.map((cell) => cell.getBoundingClientRect().width);
        const startX = event.clientX;
        const startWidth = th.getBoundingClientRect().width;
        const col = th.cellIndex;
        columns.drag(col);

        let frozen = false;
        // Freezing on first movement keeps a plain click or double-click from customizing the table.
        const move = (e: globalThis.PointerEvent) => {
            const delta = e.clientX - startX;
            if (!frozen && delta === 0) return;
            if (!frozen) columns.freeze(measured);
            frozen = true;
            columns.resize(col, Math.max(effectiveMinWidth, startWidth + delta));
        };
        const stop = () => {
            columns.drag(null);
            target.removeEventListener('pointermove', move);
            target.removeEventListener('pointerup', stop);
            target.removeEventListener('pointercancel', stop);
        };
        target.addEventListener('pointermove', move);
        target.addEventListener('pointerup', stop);
        target.addEventListener('pointercancel', stop);
    };

    return (
        <th
            ref={ref}
            scope="col"
            title={isActions ? 'Actions' : undefined}
            aria-sort={sorted === 'asc' ? 'ascending' : sorted === 'desc' ? 'descending' : undefined}
            style={effective ? { width: effective, minWidth: effectiveMinWidth } : { minWidth: effectiveMinWidth }}
            className={cx(
                'group/th relative h-9 border-r-[0.5px] border-b-[0.5px] border-(--table-edge) border-r-(--table-edge-cell) bg-[color-mix(in_srgb,var(--foreground)_3%,var(--background))] pr-4 align-middle text-xs/4 font-medium whitespace-nowrap text-muted-foreground select-none last:border-r-0 last:pr-5',
                first ? 'pl-5' : 'pl-3',
                align === 'right' && 'text-right',
                className,
            )}
        >
            <span
                className={cx('flex min-w-0 items-center gap-1.5 overflow-hidden', align === 'right' && 'justify-end')}
            >
                {isActions ? (
                    <>
                        <span className="flex size-7 shrink-0 items-center justify-center">
                            {icon ?? headerIcon(children)}
                        </span>
                        <span className="sr-only">{children}</span>
                    </>
                ) : (
                    <>
                        {icon ?? headerIcon(children)}
                        {onSort ? (
                            <button
                                type="button"
                                onClick={onSort}
                                className="flex min-w-0 cursor-pointer items-center gap-1 hover:text-foreground"
                            >
                                <span className="truncate">{children}</span>
                                <SortIcon aria-hidden className="size-3 shrink-0" />
                            </button>
                        ) : (
                            <span className="truncate">{children}</span>
                        )}
                    </>
                )}
            </span>
            {columns && !last && (
                <span
                    role="separator"
                    aria-orientation="vertical"
                    aria-label="Resize column"
                    title="Drag to resize · double-click to reset"
                    onPointerDown={startResize}
                    onDoubleClick={() => index >= 0 && columns.reset(index)}
                    onPointerEnter={() => columns.hover(index)}
                    onPointerLeave={() => columns.hover(null)}
                    // Straddles the column border: the 1px line lands exactly on it, with 5px of grab area each side.
                    className="absolute top-0 -right-1.5 z-10 flex h-full w-[11px] cursor-col-resize touch-none justify-center"
                >
                    <span className="my-2 w-px bg-transparent transition-colors group-hover/th:bg-border" />
                </span>
            )}
        </th>
    );
}

export function Tr({
    children,
    onClick,
    onContextMenu,
}: {
    children: ReactNode;
    onClick?: () => void;
    onContextMenu?: ComponentProps<'tr'>['onContextMenu'];
}) {
    return (
        <tr
            onClick={onClick}
            onContextMenu={onContextMenu}
            className={cx(
                'group/row transition-colors duration-100 hover:bg-(--table-hover) [&:last-child>td]:border-b-(--table-edge)',
                onClick && 'cursor-pointer',
            )}
        >
            {children}
        </tr>
    );
}

// Responsive visibility classes (e.g. `max-md:hidden`) must hide the <td> itself, not just its inner wrapper.
const isVisibilityClass = (token: string) => /(^|:)hidden$/.test(token);

// JSX such as `{user}@{host}` arrives as several text nodes; each would become its own flex item with a gap.
const isText = (children: ReactNode) => {
    const nodes = Children.toArray(children);
    return nodes.length > 0 && nodes.every((node) => typeof node === 'string' || typeof node === 'number');
};

export function Td({
    children,
    first,
    mono,
    muted,
    align,
    height = 56,
    className,
}: {
    children?: ReactNode;
    first?: boolean;
    mono?: boolean;
    muted?: boolean;
    align?: 'right';
    height?: number;
    className?: string;
}) {
    const tokens = (className ?? '').split(/\s+/).filter(Boolean);
    const cellClasses = tokens.filter(isVisibilityClass).join(' ');
    const innerClasses = tokens.filter((t) => !isVisibilityClass(t)).join(' ');

    return (
        <td
            className={cx(
                'overflow-hidden border-r-[0.5px] border-b-[0.5px] border-(--table-edge-cell) p-0 align-middle last:border-r-0 last:[&>div]:pr-5',
                cellClasses,
            )}
        >
            <div
                style={{ minHeight: height }}
                className={cx(
                    'flex min-w-0 items-center gap-2 overflow-hidden py-2 pr-4 text-[13px]/5 whitespace-nowrap tabular-nums [&>*]:min-w-0',
                    first ? 'pl-5' : 'pl-3',
                    muted ? 'text-muted-foreground' : 'text-foreground/90',
                    mono && 'font-mono text-xs',
                    align === 'right' && 'justify-end',
                    innerClasses,
                )}
            >
                {isText(children) ? <span className="truncate">{children}</span> : children}
            </div>
        </td>
    );
}

export interface TableFooterProps {
    children?: ReactNode;
    page?: number;
    pageSize?: number;
    total?: number;
    totalPages?: number;
    onPageChange?: (page: number) => void;
    onPageSizeChange?: (size: number) => void;
    itemLabel?: string;
}

export function TableFooter({
    children,
    page,
    pageSize,
    total,
    totalPages,
    onPageChange,
    onPageSizeChange,
    itemLabel,
}: TableFooterProps) {
    if (
        total === undefined ||
        page === undefined ||
        pageSize === undefined ||
        totalPages === undefined ||
        !onPageChange
    ) {
        return (
            <div className="shrink-0 border-t-[0.5px] border-(--table-edge) px-5 py-2.5 text-[13px]/5 text-muted-foreground tabular-nums">
                {children}
            </div>
        );
    }

    const from = total === 0 ? 0 : (page - 1) * pageSize + 1;
    const to = Math.min(total, page * pageSize);
    const showPageSizeSelector = Boolean(onPageSizeChange);
    const pageNumbers = getPageNumbers(page, totalPages);

    return (
        <nav
            aria-label="Table pagination"
            className="flex shrink-0 flex-wrap items-center justify-between gap-x-4 gap-y-2 border-t-[0.5px] border-(--table-edge) px-5 py-2.5 text-[13px]/5 text-muted-foreground tabular-nums"
        >
            <div className="flex items-center gap-3">
                {showPageSizeSelector && onPageSizeChange && (
                    <DropdownMenu>
                        <DropdownMenuTrigger
                            render={
                                <button
                                    type="button"
                                    className="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-md border border-border bg-background px-2.5 text-xs font-medium text-foreground transition-colors hover:bg-accent"
                                >
                                    <span className="text-muted-foreground">Show</span>
                                    <span className="tabular-nums">{pageSize}</span>
                                    <ChevronDown className="size-3.5 text-muted-foreground" />
                                </button>
                            }
                        />
                        <DropdownMenuContent align="start" className="min-w-28">
                            {PAGE_SIZES.map((size) => (
                                <DropdownMenuItem
                                    key={size}
                                    className="text-xs tabular-nums"
                                    onClick={() => onPageSizeChange(size)}
                                >
                                    <span>{size} rows</span>
                                    {size === pageSize && <Check className="ml-auto size-3.5" />}
                                </DropdownMenuItem>
                            ))}
                        </DropdownMenuContent>
                    </DropdownMenu>
                )}

                <span aria-live="polite">
                    {total === 0
                        ? `0 ${itemLabel ?? 'items'}`
                        : `Showing ${from}–${to} of ${total}${itemLabel ? ` ${itemLabel}` : ''}`}
                </span>
            </div>

            <div className="ml-auto flex items-center gap-1">
                <button
                    type="button"
                    onClick={() => onPageChange(page - 1)}
                    disabled={page <= 1}
                    aria-label="Previous page"
                    className="flex size-7 cursor-pointer items-center justify-center rounded-md border border-border bg-background text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:cursor-default disabled:opacity-40 disabled:hover:bg-background disabled:hover:text-muted-foreground"
                >
                    <ChevronLeft className="size-3.5" />
                </button>

                {pageNumbers.map((item) =>
                    typeof item === 'string' ? (
                        <span key={item} className="px-1.5 text-xs text-muted-foreground/70 select-none">
                            …
                        </span>
                    ) : (
                        <button
                            key={item}
                            type="button"
                            onClick={() => onPageChange(item)}
                            aria-current={item === page ? 'page' : undefined}
                            className={cx(
                                'flex h-7 min-w-7 cursor-pointer items-center justify-center rounded-md px-2 text-xs transition-colors tabular-nums',
                                item === page
                                    ? 'bg-foreground font-medium text-background'
                                    : 'border border-transparent text-muted-foreground hover:border-border hover:bg-accent hover:text-foreground',
                            )}
                        >
                            {item}
                        </button>
                    ),
                )}

                <button
                    type="button"
                    onClick={() => onPageChange(page + 1)}
                    disabled={page >= totalPages}
                    aria-label="Next page"
                    className="flex size-7 cursor-pointer items-center justify-center rounded-md border border-border bg-background text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:cursor-default disabled:opacity-40 disabled:hover:bg-background disabled:hover:text-muted-foreground"
                >
                    <ChevronRight className="size-3.5" />
                </button>
            </div>
        </nav>
    );
}

export function TableEmpty({ icon, title, hint }: { icon?: ReactNode; title: string; hint?: string }) {
    return (
        <div
            data-slot="table-empty"
            className="flex flex-col items-center justify-center rounded-xl border border-border/70 bg-card/40 px-6 py-16 text-center"
        >
            {icon && <div className="mb-3 text-muted-foreground/45">{icon}</div>}
            <p className="text-sm font-medium text-foreground">{title}</p>
            {hint && <p className="mt-1 max-w-sm text-xs text-muted-foreground">{hint}</p>}
        </div>
    );
}

/** Leading cell content: icon tile, name and an optional second line. */
export function CellTitle({
    icon,
    title,
    subtitle,
    badge,
    mono,
}: {
    icon?: ReactNode;
    title: ReactNode;
    subtitle?: ReactNode;
    badge?: ReactNode;
    /** Sets the second line in monospace, for hosts, paths and commands. */
    mono?: boolean;
}) {
    return (
        <div className="flex min-w-0 items-center gap-3">
            {icon}
            <div className="min-w-0">
                <div className="flex min-w-0 items-center gap-2">
                    <span className="truncate font-medium text-foreground">{title}</span>
                    {badge}
                </div>
                {subtitle && (
                    <div className={cx('truncate text-xs/4 text-muted-foreground', mono && 'font-mono text-[11.5px]')}>
                        {subtitle}
                    </div>
                )}
            </div>
        </div>
    );
}

export function CellIcon({ children }: { children: ReactNode }) {
    return (
        <span className="flex size-8 shrink-0 items-center justify-center rounded-lg border-[0.5px] border-border bg-foreground/[0.04] text-muted-foreground">
            {children}
        </span>
    );
}

const BADGE_TONES = {
    success: 'border-success-border bg-success-bg text-success',
    danger: 'border-danger-border bg-danger-bg text-danger',
    warning: 'border-warning-border bg-warning-bg text-warning',
    info: 'border-info-border bg-info-bg text-info',
    neutral: 'border-neutral-border bg-neutral-bg text-neutral',
};

export function StatusBadge({ tone, children }: { tone: keyof typeof BADGE_TONES; children: ReactNode }) {
    return (
        <span
            className={cx(
                'inline-flex shrink-0 items-center gap-1.5 rounded-full border px-2 py-px text-[11.5px]/4 font-medium',
                BADGE_TONES[tone],
            )}
        >
            <span aria-hidden className="size-1.5 rounded-full bg-current" />
            {children}
        </span>
    );
}

export function TestBadge({ status }: { status: string | undefined }) {
    if (status === 'success') return <StatusBadge tone="success">Connected</StatusBadge>;
    if (status === 'failed') return <StatusBadge tone="danger">Failed</StatusBadge>;
    if (status === 'testing') return <StatusBadge tone="warning">Testing…</StatusBadge>;
    return <StatusBadge tone="neutral">Not tested</StatusBadge>;
}

/** Neutral label for a kind or category. */
export function Chip({ children }: { children: ReactNode }) {
    return (
        <span className="inline-flex shrink-0 items-center rounded-md border-[0.5px] border-border bg-foreground/[0.04] px-1.5 py-px text-[11.5px]/4 font-medium text-muted-foreground">
            {children}
        </span>
    );
}

/** Actions cell content. Clicks stay here, including those from menus portalled out of it. */
export function RowActions({ children }: { children: ReactNode }) {
    return (
        <div className="flex items-center gap-0.5" onClick={(e) => e.stopPropagation()}>
            {children}
        </div>
    );
}

export function RowAction({
    label,
    danger,
    children,
    ...props
}: ComponentProps<'button'> & { label: string; danger?: boolean }) {
    return (
        <button
            type="button"
            title={label}
            aria-label={label}
            {...props}
            className={cx(
                'flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors focus-visible:outline-2 focus-visible:outline-ring disabled:cursor-default disabled:opacity-40',
                danger ? 'hover:bg-danger-bg hover:text-danger' : 'hover:bg-foreground/[0.07] hover:text-foreground',
            )}
        >
            {children}
        </button>
    );
}

export function PaginationFooter({
    pagination,
    noun,
    plural = `${noun}s`,
}: {
    pagination: ReturnType<typeof usePagination<unknown>>;
    noun: string;
    plural?: string;
}) {
    return (
        <TableFooter
            page={pagination.page}
            pageSize={pagination.pageSize}
            total={pagination.total}
            totalPages={pagination.totalPages}
            onPageChange={pagination.setPage}
            onPageSizeChange={pagination.setPageSize}
            itemLabel={pagination.total === 1 ? noun : plural}
        />
    );
}
