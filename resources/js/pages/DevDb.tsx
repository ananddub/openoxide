import { Head } from '@inertiajs/react';
import {
    ArrowDown,
    ArrowUp,
    Check,
    ChevronLeft,
    ChevronRight,
    ChevronsUpDown,
    CircleAlert,
    Copy,
    Database,
    Eye,
    Hash,
    History,
    KeyRound,
    Link2,
    Loader2,
    Play,
    RefreshCw,
    Search,
    Table2,
    Terminal,
    X,
} from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { YamlCodeEditor } from '../components/YamlCodeEditor';
import { Button } from '../components/ui/button';
import { cn } from '../lib/utils';
import { csrfToken } from '../lib/csrfToken';

type Cell = string | number | null | { blob: string; size: number };

interface TableSummary {
    name: string;
    kind: string;
    rows: number;
}

interface ColumnInfo {
    cid: number;
    name: string;
    type: string;
    notnull: boolean;
    default: string | null;
    pk: number;
}

interface IndexInfo {
    name: string;
    unique: boolean;
    origin: string;
    columns: string[];
}

interface ForeignKeyInfo {
    from: string;
    table: string;
    to: string | null;
}

interface TableData {
    name: string;
    columns: ColumnInfo[];
    indexes: IndexInfo[];
    foreignKeys: ForeignKeyInfo[];
    ddl: string | null;
    rows: Cell[][];
    total: number;
    page: number;
    perPage: number;
}

interface QueryResult {
    kind: 'rows' | 'statement' | 'error';
    columns: string[];
    rows: Cell[][];
    affected?: number;
    truncated?: boolean;
    error?: string;
    elapsedMs: number;
}

interface GridColumn {
    name: string;
    type?: string;
    pk?: boolean;
}

interface Inspected {
    column: string;
    row: number;
    value: Cell;
}

type Tab = 'data' | 'schema' | 'query';

const PER_PAGE_OPTIONS = [25, 50, 100, 250];
const HISTORY_KEY = 'openoxide.devdb.history';
const DEFAULT_SQL = "SELECT name, type FROM sqlite_master\nWHERE type IN ('table', 'view')\nORDER BY name;";

const formatter = new Intl.NumberFormat();

function formatBytes(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

function cellText(value: Cell): string {
    if (value === null) return 'NULL';
    if (typeof value === 'object') return `<blob ${formatBytes(value.size)}>`;
    return String(value);
}

function prettyValue(value: Cell): string {
    if (value === null || typeof value === 'object') return cellText(value);
    const text = String(value);
    if (typeof value === 'string' && /^\s*[{[]/.test(text)) {
        try {
            return JSON.stringify(JSON.parse(text), null, 2);
        } catch {
            return text;
        }
    }
    return text;
}

async function api<T>(url: string, init?: RequestInit): Promise<T> {
    const response = await fetch(url, {
        ...init,
        headers: {
            Accept: 'application/json',
            'Content-Type': 'application/json',
            'X-XSRF-TOKEN': csrfToken(),
        },
        credentials: 'same-origin',
    });
    if (!response.ok) throw new Error(`Request failed (${response.status})`);
    return (await response.json()) as T;
}

function useCopy() {
    const [copied, setCopied] = useState(false);
    const copy = useCallback((text: string) => {
        void navigator.clipboard?.writeText(text);
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1200);
    }, []);
    return { copied, copy };
}

function TypeBadge({ type }: { type: string }) {
    return (
        <span className="rounded bg-muted px-1.5 py-px font-mono text-[10px] tracking-wide text-muted-foreground uppercase">
            {type || 'any'}
        </span>
    );
}

function CellValue({ value }: { value: Cell }) {
    if (value === null) return <span className="text-muted-foreground/60 italic">NULL</span>;
    if (typeof value === 'object') {
        return (
            <span className="rounded bg-muted px-1.5 py-px text-[11px] text-muted-foreground">
                blob · {formatBytes(value.size)}
            </span>
        );
    }
    if (typeof value === 'number') return <span className="text-sky-700 tabular-nums dark:text-sky-300">{value}</span>;
    return <span>{value}</span>;
}

function ResultGrid({
    columns,
    rows,
    sort,
    onSort,
    inspected,
    onInspect,
    rowOffset = 0,
}: {
    columns: GridColumn[];
    rows: Cell[][];
    sort?: { column: string; dir: 'asc' | 'desc' } | null;
    onSort?: (column: string) => void;
    inspected: Inspected | null;
    onInspect: (cell: Inspected | null) => void;
    rowOffset?: number;
}) {
    return (
        <div className="min-h-0 flex-1 overflow-auto">
            <table className="w-max min-w-full border-separate border-spacing-0 text-[12.5px]">
                <thead className="sticky top-0 z-10">
                    <tr>
                        <th className="sticky left-0 z-20 w-12 border-r border-b border-border bg-muted-solid px-2 py-2 text-right font-mono text-[10px] font-medium text-muted-foreground/70">
                            #
                        </th>
                        {columns.map((column) => {
                            const active = sort?.column === column.name;
                            const SortIcon = active ? (sort.dir === 'asc' ? ArrowUp : ArrowDown) : ChevronsUpDown;
                            return (
                                <th
                                    key={column.name}
                                    className="border-r border-b border-border bg-muted-solid px-0 text-left font-medium last:border-r-0"
                                >
                                    <button
                                        type="button"
                                        disabled={!onSort}
                                        onClick={() => onSort?.(column.name)}
                                        className={cn(
                                            'group flex w-full items-center gap-1.5 px-3 py-2 text-left whitespace-nowrap',
                                            onSort && 'cursor-pointer hover:bg-accent',
                                        )}
                                    >
                                        {column.pk && (
                                            <KeyRound className="size-3 text-amber-600 dark:text-amber-400" />
                                        )}
                                        <span className="font-mono text-xs text-foreground">{column.name}</span>
                                        {column.type !== undefined && column.type !== '' && (
                                            <span className="font-mono text-[10px] text-muted-foreground/70 uppercase">
                                                {column.type}
                                            </span>
                                        )}
                                        {onSort && (
                                            <SortIcon
                                                className={cn(
                                                    'ml-auto size-3 shrink-0',
                                                    active
                                                        ? 'text-foreground'
                                                        : 'text-muted-foreground/40 group-hover:text-muted-foreground',
                                                )}
                                            />
                                        )}
                                    </button>
                                </th>
                            );
                        })}
                    </tr>
                </thead>
                <tbody>
                    {rows.map((row, rowIndex) => (
                        <tr key={rowIndex} className="group/row">
                            <td className="sticky left-0 z-[1] border-r border-b border-border/70 bg-card px-2 py-1.5 text-right font-mono text-[10px] text-muted-foreground/60 tabular-nums group-hover/row:bg-[var(--table-hover)]">
                                {rowOffset + rowIndex + 1}
                            </td>
                            {row.map((value, columnIndex) => {
                                const selected =
                                    inspected?.row === rowIndex && inspected.column === columns[columnIndex]?.name;
                                return (
                                    <td
                                        key={columnIndex}
                                        onClick={() =>
                                            onInspect(
                                                selected
                                                    ? null
                                                    : {
                                                          column: columns[columnIndex]?.name ?? '',
                                                          row: rowIndex,
                                                          value,
                                                      },
                                            )
                                        }
                                        className={cn(
                                            'max-w-[360px] cursor-default truncate border-r border-b border-border/70 px-3 py-1.5 font-mono whitespace-nowrap last:border-r-0',
                                            'group-hover/row:bg-[var(--table-hover)]',
                                            selected &&
                                                'bg-primary/10 outline outline-1 -outline-offset-1 outline-primary/50',
                                        )}
                                    >
                                        <CellValue value={value} />
                                    </td>
                                );
                            })}
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}

function Inspector({ cell, onClose }: { cell: Inspected; onClose: () => void }) {
    const { copied, copy } = useCopy();
    const text = prettyValue(cell.value);
    return (
        <aside className="flex w-80 shrink-0 flex-col border-l border-border bg-card max-lg:hidden">
            <div className="flex h-10 shrink-0 items-center gap-2 border-b border-border px-3">
                <Eye className="size-3.5 text-muted-foreground" />
                <span className="truncate font-mono text-xs font-medium">{cell.column}</span>
                <span className="text-[11px] text-muted-foreground">row {cell.row + 1}</span>
                <div className="ml-auto flex items-center gap-0.5">
                    <Button variant="ghost" size="icon-xs" aria-label="Copy value" onClick={() => copy(text)}>
                        {copied ? <Check className="text-emerald-500" /> : <Copy />}
                    </Button>
                    <Button variant="ghost" size="icon-xs" aria-label="Close inspector" onClick={onClose}>
                        <X />
                    </Button>
                </div>
            </div>
            <pre className="min-h-0 flex-1 overflow-auto p-3 font-mono text-xs leading-5 break-words whitespace-pre-wrap">
                {cell.value === null ? <span className="text-muted-foreground italic">NULL</span> : text}
            </pre>
            <div className="shrink-0 border-t border-border px-3 py-2 text-[11px] text-muted-foreground">
                {cell.value === null
                    ? 'null'
                    : typeof cell.value === 'object'
                      ? 'blob'
                      : `${typeof cell.value === 'number' ? 'number' : 'text'} · ${text.length} chars`}
            </div>
        </aside>
    );
}

function Pagination({
    data,
    onPage,
    onPerPage,
}: {
    data: TableData;
    onPage: (page: number) => void;
    onPerPage: (perPage: number) => void;
}) {
    const pages = Math.max(1, Math.ceil(data.total / data.perPage));
    const from = data.total === 0 ? 0 : (data.page - 1) * data.perPage + 1;
    const to = Math.min(data.total, data.page * data.perPage);
    return (
        <div className="flex h-10 shrink-0 items-center gap-3 border-t border-border bg-card px-3 text-xs text-muted-foreground">
            <span className="tabular-nums">
                {formatter.format(from)}–{formatter.format(to)} of {formatter.format(data.total)} rows
            </span>
            <div className="ml-auto flex items-center gap-2">
                <select
                    aria-label="Rows per page"
                    value={data.perPage}
                    onChange={(event) => onPerPage(Number(event.target.value))}
                    className="h-7 cursor-pointer rounded-md border border-input bg-card px-2 text-xs text-foreground outline-none focus:ring-2 focus:ring-ring/30"
                >
                    {PER_PAGE_OPTIONS.map((option) => (
                        <option key={option} value={option}>
                            {option} / page
                        </option>
                    ))}
                </select>
                <Button
                    variant="outline"
                    size="icon-xs"
                    aria-label="Previous page"
                    disabled={data.page <= 1}
                    onClick={() => onPage(data.page - 1)}
                >
                    <ChevronLeft />
                </Button>
                <span className="min-w-16 text-center tabular-nums">
                    {data.page} / {pages}
                </span>
                <Button
                    variant="outline"
                    size="icon-xs"
                    aria-label="Next page"
                    disabled={data.page >= pages}
                    onClick={() => onPage(data.page + 1)}
                >
                    <ChevronRight />
                </Button>
            </div>
        </div>
    );
}

function DataView({
    name,
    refreshKey,
    onData,
}: {
    name: string;
    refreshKey: number;
    onData: (data: TableData) => void;
}) {
    const [data, setData] = useState<TableData | null>(null);
    const [loading, setLoading] = useState(true);
    const [error, setError] = useState<string | null>(null);
    const [page, setPage] = useState(1);
    const [perPage, setPerPage] = useState(50);
    const [sort, setSort] = useState<{ column: string; dir: 'asc' | 'desc' } | null>(null);
    const [searchInput, setSearchInput] = useState('');
    const [search, setSearch] = useState('');
    const [inspected, setInspected] = useState<Inspected | null>(null);

    useEffect(() => {
        const timer = window.setTimeout(() => {
            setSearch(searchInput.trim());
            setPage(1);
        }, 250);
        return () => window.clearTimeout(timer);
    }, [searchInput]);

    useEffect(() => {
        const controller = new AbortController();
        const params = new URLSearchParams({ page: String(page), per_page: String(perPage) });
        if (sort) {
            params.set('sort', sort.column);
            params.set('dir', sort.dir);
        }
        if (search) params.set('search', search);

        setLoading(true);
        api<TableData>(`/dev/db/tables/${encodeURIComponent(name)}?${params}`, { signal: controller.signal })
            .then((next) => {
                setData(next);
                setError(null);
                setInspected(null);
                onData(next);
            })
            .catch((failure: unknown) => {
                if (!controller.signal.aborted) setError(failure instanceof Error ? failure.message : 'Failed to load');
            })
            .finally(() => {
                if (!controller.signal.aborted) setLoading(false);
            });
        return () => controller.abort();
        // onData is stable from the parent's perspective; refetch only on query changes.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [name, page, perPage, sort, search, refreshKey]);

    const columns = useMemo<GridColumn[]>(
        () => data?.columns.map((column) => ({ name: column.name, type: column.type, pk: column.pk > 0 })) ?? [],
        [data],
    );

    const toggleSort = (column: string) => {
        setPage(1);
        setSort((current) =>
            current?.column !== column
                ? { column, dir: 'asc' }
                : current.dir === 'asc'
                  ? { column, dir: 'desc' }
                  : null,
        );
    };

    return (
        <div className="flex min-h-0 flex-1 flex-col">
            <div className="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
                <div className="relative w-64 max-w-full">
                    <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <input
                        value={searchInput}
                        onChange={(event) => setSearchInput(event.target.value)}
                        placeholder="Search all columns…"
                        className="h-7 w-full rounded-md border border-input bg-card pr-2 pl-8 text-xs outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30"
                    />
                </div>
                {sort && (
                    <button
                        type="button"
                        onClick={() => setSort(null)}
                        className="inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-md border border-border bg-muted/50 px-2 font-mono text-[11px] hover:bg-accent"
                    >
                        {sort.column} {sort.dir}
                        <X className="size-3 text-muted-foreground" />
                    </button>
                )}
                {loading && <Loader2 className="ml-auto size-3.5 animate-spin text-muted-foreground" />}
            </div>

            {error ? (
                <div className="m-4 flex items-center gap-2 rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive">
                    <CircleAlert className="size-4" />
                    {error}
                </div>
            ) : (
                data && (
                    <>
                        <div className="flex min-h-0 flex-1">
                            <div
                                className={cn(
                                    'flex min-w-0 flex-1 flex-col transition-opacity',
                                    loading && 'opacity-60',
                                )}
                            >
                                {data.rows.length === 0 ? (
                                    <div className="flex flex-1 flex-col items-center justify-center gap-2 text-sm text-muted-foreground">
                                        <Table2 className="size-7 opacity-50" />
                                        {search ? `No rows match “${search}”` : 'This table is empty'}
                                    </div>
                                ) : (
                                    <ResultGrid
                                        columns={columns}
                                        rows={data.rows}
                                        sort={sort}
                                        onSort={toggleSort}
                                        inspected={inspected}
                                        onInspect={setInspected}
                                        rowOffset={(data.page - 1) * data.perPage}
                                    />
                                )}
                            </div>
                            {inspected && <Inspector cell={inspected} onClose={() => setInspected(null)} />}
                        </div>
                        <Pagination
                            data={data}
                            onPage={setPage}
                            onPerPage={(next) => {
                                setPerPage(next);
                                setPage(1);
                            }}
                        />
                    </>
                )
            )}
        </div>
    );
}

function SchemaSection({ title, count, children }: { title: string; count?: number; children: ReactNode }) {
    return (
        <section className="overflow-hidden rounded-lg border border-border bg-card">
            <h3 className="flex items-center gap-2 border-b border-border bg-muted/40 px-4 py-2 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
                {title}
                {count !== undefined && (
                    <span className="rounded-full bg-muted px-1.5 text-[10px] tabular-nums">{count}</span>
                )}
            </h3>
            {children}
        </section>
    );
}

function SchemaView({ data }: { data: TableData | null }) {
    const { copied, copy } = useCopy();
    if (!data) {
        return (
            <div className="flex flex-1 items-center justify-center text-muted-foreground">
                <Loader2 className="size-5 animate-spin" />
            </div>
        );
    }
    const foreignKeys = new Map(data.foreignKeys.map((key) => [key.from, key]));

    return (
        <div className="min-h-0 flex-1 space-y-4 overflow-auto p-4">
            <SchemaSection title="Columns" count={data.columns.length}>
                <table className="w-full text-[12.5px]">
                    <thead>
                        <tr className="border-b border-border text-left text-[11px] text-muted-foreground">
                            <th className="w-10 px-4 py-2 font-medium">#</th>
                            <th className="px-2 py-2 font-medium">Name</th>
                            <th className="px-2 py-2 font-medium">Type</th>
                            <th className="px-2 py-2 font-medium">Constraints</th>
                            <th className="px-2 py-2 font-medium">Default</th>
                            <th className="px-4 py-2 font-medium">References</th>
                        </tr>
                    </thead>
                    <tbody>
                        {data.columns.map((column) => {
                            const reference = foreignKeys.get(column.name);
                            return (
                                <tr
                                    key={column.cid}
                                    className="border-b border-border/60 last:border-b-0 hover:bg-[var(--table-hover)]"
                                >
                                    <td className="px-4 py-2 font-mono text-[11px] text-muted-foreground/60">
                                        {column.cid}
                                    </td>
                                    <td className="px-2 py-2 font-mono font-medium">{column.name}</td>
                                    <td className="px-2 py-2">
                                        <TypeBadge type={column.type} />
                                    </td>
                                    <td className="px-2 py-2">
                                        <div className="flex flex-wrap gap-1.5">
                                            {column.pk > 0 && (
                                                <span className="inline-flex items-center gap-1 rounded bg-amber-500/15 px-1.5 py-px text-[10px] font-medium text-amber-700 dark:text-amber-300">
                                                    <KeyRound className="size-3" />
                                                    PK
                                                </span>
                                            )}
                                            {column.notnull ? (
                                                <span className="rounded bg-sky-500/15 px-1.5 py-px text-[10px] font-medium text-sky-700 dark:text-sky-300">
                                                    NOT NULL
                                                </span>
                                            ) : (
                                                <span className="rounded bg-muted px-1.5 py-px text-[10px] text-muted-foreground">
                                                    nullable
                                                </span>
                                            )}
                                        </div>
                                    </td>
                                    <td className="px-2 py-2 font-mono text-xs text-muted-foreground">
                                        {column.default ?? <span className="opacity-40">—</span>}
                                    </td>
                                    <td className="px-4 py-2 font-mono text-xs">
                                        {reference ? (
                                            <span className="inline-flex items-center gap-1 text-violet-700 dark:text-violet-300">
                                                <Link2 className="size-3" />
                                                {reference.table}.{reference.to ?? 'id'}
                                            </span>
                                        ) : (
                                            <span className="text-muted-foreground opacity-40">—</span>
                                        )}
                                    </td>
                                </tr>
                            );
                        })}
                    </tbody>
                </table>
            </SchemaSection>

            <SchemaSection title="Indexes" count={data.indexes.length}>
                {data.indexes.length === 0 ? (
                    <p className="px-4 py-3 text-xs text-muted-foreground">No indexes.</p>
                ) : (
                    <ul>
                        {data.indexes.map((index) => (
                            <li
                                key={index.name}
                                className="flex flex-wrap items-center gap-2 border-b border-border/60 px-4 py-2 text-xs last:border-b-0"
                            >
                                <Hash className="size-3.5 text-muted-foreground" />
                                <span className="font-mono font-medium">{index.name}</span>
                                <span className="font-mono text-muted-foreground">({index.columns.join(', ')})</span>
                                {index.unique && (
                                    <span className="rounded bg-emerald-500/15 px-1.5 py-px text-[10px] font-medium text-emerald-700 dark:text-emerald-300">
                                        UNIQUE
                                    </span>
                                )}
                                <span className="rounded bg-muted px-1.5 py-px text-[10px] text-muted-foreground">
                                    {index.origin === 'pk'
                                        ? 'primary key'
                                        : index.origin === 'u'
                                          ? 'constraint'
                                          : 'created'}
                                </span>
                            </li>
                        ))}
                    </ul>
                )}
            </SchemaSection>

            {data.ddl && (
                <SchemaSection title="DDL">
                    <div className="relative">
                        <Button
                            variant="ghost"
                            size="icon-xs"
                            aria-label="Copy DDL"
                            className="absolute top-2 right-2"
                            onClick={() => copy(data.ddl ?? '')}
                        >
                            {copied ? <Check className="text-emerald-500" /> : <Copy />}
                        </Button>
                        <pre className="overflow-auto p-4 font-mono text-xs leading-5 whitespace-pre-wrap text-muted-foreground">
                            {data.ddl}
                        </pre>
                    </div>
                </SchemaSection>
            )}
        </div>
    );
}

function QueryView({ initialSql, onRan }: { initialSql: string | null; onRan: () => void }) {
    const [sql, setSql] = useState(initialSql ?? localStorage.getItem(`${HISTORY_KEY}.draft`) ?? DEFAULT_SQL);
    const [running, setRunning] = useState(false);
    const [result, setResult] = useState<QueryResult | null>(null);
    const [inspected, setInspected] = useState<Inspected | null>(null);
    const [history, setHistory] = useState<string[]>(() => {
        try {
            return JSON.parse(localStorage.getItem(HISTORY_KEY) ?? '[]') as string[];
        } catch {
            return [];
        }
    });
    const [showHistory, setShowHistory] = useState(false);
    const sqlRef = useRef(sql);
    sqlRef.current = sql;

    useEffect(() => {
        if (initialSql) setSql(initialSql);
    }, [initialSql]);

    useEffect(() => {
        localStorage.setItem(`${HISTORY_KEY}.draft`, sql);
    }, [sql]);

    const run = useCallback(async () => {
        const statement = sqlRef.current.trim();
        if (!statement) return;
        setRunning(true);
        try {
            const next = await api<QueryResult>('/dev/db/query', {
                method: 'POST',
                body: JSON.stringify({ sql: statement }),
            });
            setResult(next);
            setInspected(null);
            if (next.kind !== 'error') {
                setHistory((previous) => {
                    const updated = [statement, ...previous.filter((entry) => entry !== statement)].slice(0, 20);
                    localStorage.setItem(HISTORY_KEY, JSON.stringify(updated));
                    return updated;
                });
                if (next.kind === 'statement') onRan();
            }
        } catch (failure) {
            setResult({
                kind: 'error',
                columns: [],
                rows: [],
                error: failure instanceof Error ? failure.message : 'Request failed',
                elapsedMs: 0,
            });
        } finally {
            setRunning(false);
        }
    }, [onRan]);

    const columns = useMemo<GridColumn[]>(() => result?.columns.map((name) => ({ name })) ?? [], [result]);

    return (
        <div className="flex min-h-0 flex-1 flex-col">
            <div className="relative h-48 shrink-0 border-b border-border">
                <YamlCodeEditor
                    key="sql-editor"
                    value={sql}
                    onChange={setSql}
                    onSave={() => void run()}
                    language="sql"
                    lint={false}
                    className="min-h-0"
                />
            </div>
            <div className="flex h-11 shrink-0 items-center gap-3 border-b border-border px-3">
                <Button size="sm" onClick={() => void run()} disabled={running || !sql.trim()}>
                    {running ? <Loader2 className="animate-spin" /> : <Play />}
                    Run
                </Button>
                <kbd className="rounded border border-border bg-muted px-1.5 py-px font-mono text-[10px] text-muted-foreground">
                    Ctrl/⌘ ↵
                </kbd>
                <div className="relative">
                    <Button variant="ghost" size="sm" onClick={() => setShowHistory((open) => !open)}>
                        <History />
                        History
                    </Button>
                    {showHistory && (
                        <div className="absolute top-9 left-0 z-30 max-h-72 w-[420px] overflow-auto rounded-lg border border-border bg-popover p-1 shadow-lg">
                            {history.length === 0 ? (
                                <p className="px-3 py-2 text-xs text-muted-foreground">No queries yet.</p>
                            ) : (
                                history.map((entry) => (
                                    <button
                                        key={entry}
                                        type="button"
                                        onClick={() => {
                                            setSql(entry);
                                            setShowHistory(false);
                                        }}
                                        className="block w-full cursor-pointer truncate rounded-md px-3 py-1.5 text-left font-mono text-xs hover:bg-accent"
                                    >
                                        {entry.replace(/\s+/g, ' ')}
                                    </button>
                                ))
                            )}
                        </div>
                    )}
                </div>
                {result && (
                    <div className="ml-auto text-xs text-muted-foreground tabular-nums">
                        {result.kind === 'rows' &&
                            `${formatter.format(result.rows.length)} rows${result.truncated ? ' (truncated)' : ''} · `}
                        {result.kind === 'statement' && `${formatter.format(result.affected ?? 0)} rows affected · `}
                        {result.elapsedMs.toFixed(1)} ms
                    </div>
                )}
            </div>

            <div className="flex min-h-0 flex-1">
                <div className="flex min-w-0 flex-1 flex-col">
                    {!result && (
                        <div className="flex flex-1 flex-col items-center justify-center gap-2 text-sm text-muted-foreground">
                            <Terminal className="size-7 opacity-50" />
                            Run a query to see results
                        </div>
                    )}
                    {result?.kind === 'error' && (
                        <div className="m-4 flex items-start gap-2 rounded-md border border-destructive/30 bg-destructive/10 px-3 py-2.5 font-mono text-xs text-destructive">
                            <CircleAlert className="mt-px size-4 shrink-0" />
                            <span className="break-words whitespace-pre-wrap">{result.error}</span>
                        </div>
                    )}
                    {result?.kind === 'statement' && (
                        <div className="m-4 flex items-center gap-2 rounded-md border border-emerald-500/30 bg-emerald-500/10 px-3 py-2.5 text-xs text-emerald-700 dark:text-emerald-300">
                            <Check className="size-4" />
                            Statement executed · {formatter.format(result.affected ?? 0)} rows affected
                        </div>
                    )}
                    {result?.kind === 'rows' &&
                        (result.columns.length === 0 || result.rows.length === 0 ? (
                            <div className="flex flex-1 items-center justify-center text-sm text-muted-foreground">
                                Query returned no rows
                            </div>
                        ) : (
                            <ResultGrid
                                columns={columns}
                                rows={result.rows}
                                inspected={inspected}
                                onInspect={setInspected}
                            />
                        ))}
                </div>
                {inspected && <Inspector cell={inspected} onClose={() => setInspected(null)} />}
            </div>
        </div>
    );
}

export default function DevDb({
    tables,
    sizeBytes,
    sqliteVersion,
}: {
    tables: TableSummary[];
    sizeBytes: number;
    sqliteVersion: string;
}) {
    const [selected, setSelected] = useState<string | null>(() => {
        const hash = decodeURIComponent(window.location.hash.slice(1));
        return tables.find((table) => table.name === hash)?.name ?? tables[0]?.name ?? null;
    });
    const [tab, setTab] = useState<Tab>('data');
    const [filter, setFilter] = useState('');
    const [refreshKey, setRefreshKey] = useState(0);
    const [schema, setSchema] = useState<TableData | null>(null);
    const [queryDraft, setQueryDraft] = useState<string | null>(null);

    const visible = useMemo(
        () => tables.filter((table) => table.name.toLowerCase().includes(filter.trim().toLowerCase())),
        [tables, filter],
    );
    const current = tables.find((table) => table.name === selected) ?? null;

    const select = (name: string) => {
        setSelected(name);
        setSchema((previous) => (previous?.name === name ? previous : null));
        if (tab === 'query') setTab('data');
        window.history.replaceState(null, '', `#${encodeURIComponent(name)}`);
    };

    const tabs: { id: Tab; label: string; icon: typeof Table2 }[] = [
        { id: 'data', label: 'Data', icon: Table2 },
        { id: 'schema', label: 'Schema', icon: Database },
        { id: 'query', label: 'SQL', icon: Terminal },
    ];

    return (
        <>
            <Head title="SQLite Studio" />
            <div className="flex shrink-0 flex-wrap items-end justify-between gap-2">
                <div>
                    <h1 className="flex items-center gap-2 text-xl font-semibold tracking-tight">
                        SQLite Studio
                        <span className="rounded-full bg-amber-500/15 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-amber-700 uppercase dark:text-amber-300">
                            dev only
                        </span>
                    </h1>
                    <p className="mt-0.5 text-sm text-muted-foreground">
                        {tables.length} tables · {formatBytes(sizeBytes)} · SQLite {sqliteVersion}
                    </p>
                </div>
            </div>

            <div className="flex h-[calc(100vh-11.5rem)] min-h-[520px] overflow-hidden rounded-xl border border-border bg-card shadow-sm">
                <aside className="flex w-64 shrink-0 flex-col border-r border-border bg-muted/20 max-md:w-48">
                    <div className="shrink-0 border-b border-border p-2">
                        <div className="relative">
                            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                            <input
                                value={filter}
                                onChange={(event) => setFilter(event.target.value)}
                                placeholder="Filter tables…"
                                className="h-8 w-full rounded-md border border-input bg-card pr-2 pl-8 text-xs outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30"
                            />
                        </div>
                    </div>
                    <nav className="min-h-0 flex-1 overflow-y-auto p-1.5">
                        {visible.map((table) => {
                            const active = table.name === selected;
                            return (
                                <button
                                    key={table.name}
                                    type="button"
                                    onClick={() => select(table.name)}
                                    className={cn(
                                        'flex w-full cursor-pointer items-center gap-2 rounded-md px-2 py-1.5 text-left text-[12.5px] transition-colors',
                                        active
                                            ? 'bg-primary/10 font-medium text-foreground'
                                            : 'text-muted-foreground hover:bg-accent hover:text-foreground',
                                    )}
                                >
                                    {table.kind === 'view' ? (
                                        <Eye className="size-3.5 shrink-0" />
                                    ) : (
                                        <Table2 className={cn('size-3.5 shrink-0', active && 'text-primary')} />
                                    )}
                                    <span className="min-w-0 flex-1 truncate font-mono">{table.name}</span>
                                    <span className="shrink-0 text-[10px] tabular-nums text-muted-foreground/70">
                                        {formatter.format(table.rows)}
                                    </span>
                                </button>
                            );
                        })}
                        {visible.length === 0 && (
                            <p className="px-3 py-6 text-center text-xs text-muted-foreground">No tables match.</p>
                        )}
                    </nav>
                </aside>

                <section className="flex min-w-0 flex-1 flex-col">
                    <div className="flex h-11 shrink-0 items-center gap-1 border-b border-border px-2">
                        {tabs.map(({ id, label, icon: Icon }) => (
                            <button
                                key={id}
                                type="button"
                                onClick={() => setTab(id)}
                                className={cn(
                                    'relative inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-md px-3 text-xs font-medium transition-colors',
                                    tab === id
                                        ? 'bg-accent text-foreground'
                                        : 'text-muted-foreground hover:bg-accent/60 hover:text-foreground',
                                )}
                            >
                                <Icon className="size-3.5" />
                                {label}
                            </button>
                        ))}
                        {current && tab !== 'query' && (
                            <div className="ml-3 flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
                                <span className="truncate font-mono font-medium text-foreground">{current.name}</span>
                                <span className="tabular-nums">
                                    {formatter.format(current.rows)} {current.rows === 1 ? 'row' : 'rows'}
                                </span>
                            </div>
                        )}
                        <div className="ml-auto flex items-center gap-1">
                            {current && tab !== 'query' && (
                                <Button
                                    variant="ghost"
                                    size="sm"
                                    onClick={() => {
                                        setQueryDraft(`SELECT * FROM "${current.name.replace(/"/g, '""')}" LIMIT 100;`);
                                        setTab('query');
                                    }}
                                >
                                    <Terminal />
                                    Query
                                </Button>
                            )}
                            <Button
                                variant="ghost"
                                size="icon-sm"
                                aria-label="Refresh"
                                onClick={() => setRefreshKey((key) => key + 1)}
                            >
                                <RefreshCw />
                            </Button>
                        </div>
                    </div>

                    {tab === 'query' && (
                        <QueryView initialSql={queryDraft} onRan={() => setRefreshKey((key) => key + 1)} />
                    )}
                    {tab !== 'query' && !selected && (
                        <div className="flex flex-1 items-center justify-center text-sm text-muted-foreground">
                            Select a table
                        </div>
                    )}
                    {tab !== 'query' && selected && (
                        <>
                            <div className={cn('flex min-h-0 flex-1 flex-col', tab !== 'data' && 'hidden')}>
                                <DataView key={selected} name={selected} refreshKey={refreshKey} onData={setSchema} />
                            </div>
                            {tab === 'schema' && <SchemaView data={schema} />}
                        </>
                    )}
                </section>
            </div>
        </>
    );
}
