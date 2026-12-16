import {
    Activity,
    ArrowDownAZ,
    ArrowUpDown,
    ArrowUpZA,
    Boxes,
    CalendarArrowDown,
    CalendarArrowUp,
    Check,
    CircleSlash,
    Globe,
    Layers,
    RefreshCw,
    Rocket,
    Search,
    Server,
    Square,
    Trash2,
    X,
} from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useState } from 'react';
import { LibsqlIcon, MariadbIcon, MongodbIcon, MysqlIcon, PostgresqlIcon, RedisIcon } from '../icons/BrandLogos';
import { cn } from '../../lib/utils';
import { serverOption } from '../shared/ResourceIcons';
import { ToolbarButton, ToolbarMenu } from '../ListKit';
import { Popover, PopoverContent, PopoverTrigger } from '../ui/popover';
import { dotOption } from '../shared/OptionIcons';

export type ServiceSort = 'newest' | 'oldest' | 'name-asc' | 'name-desc' | 'type';

export const SORT_OPTIONS: { value: ServiceSort; label: string }[] = [
    { value: 'newest', label: 'Newest' },
    { value: 'oldest', label: 'Oldest' },
    { value: 'name-asc', label: 'Name (A-Z)' },
    { value: 'name-desc', label: 'Name (Z-A)' },
    { value: 'type', label: 'Type' },
];

export const SERVICE_TYPES = [
    { value: 'app', label: 'Application' },
    { value: 'compose', label: 'Compose' },
    { value: 'postgres', label: 'Postgres' },
    { value: 'mysql', label: 'MySQL' },
    { value: 'mariadb', label: 'MariaDB' },
    { value: 'mongodb', label: 'MongoDB' },
    { value: 'redis', label: 'Redis' },
    { value: 'libsql', label: 'LibSQL' },
];

interface Sortable {
    id: number;
    name: string;
    kind: string;
    db_kind: string | null;
    created_at?: string;
}

/** The filterable type of a service: its kind, or the engine for a database. */
export function serviceType(service: Pick<Sortable, 'kind' | 'db_kind'>): string {
    return service.kind === 'database' ? (service.db_kind ?? 'database') : service.kind;
}

export function sortServices<T extends Sortable>(services: T[], sort: ServiceSort): T[] {
    const created = (s: T) => (s.created_at ? Date.parse(s.created_at) : 0) || s.id;
    const byName = (a: T, b: T) => a.name.localeCompare(b.name, undefined, { sensitivity: 'base' });
    return [...services].sort((a, b) => {
        switch (sort) {
            case 'oldest':
                return created(a) - created(b);
            case 'name-asc':
                return byName(a, b);
            case 'name-desc':
                return byName(b, a);
            case 'type':
                return serviceType(a).localeCompare(serviceType(b)) || byName(a, b);
            default:
                return created(b) - created(a);
        }
    });
}

/** A string setting kept in localStorage; falls back to `initial` until the stored value is read. */
export function useStoredChoice<T extends string>(key: string, initial: T, allowed: readonly T[]) {
    const storageKey = `openoxide.${key}`;
    const [value, setValue] = useState<T>(initial);

    useEffect(() => {
        try {
            const stored = window.localStorage.getItem(storageKey) as T | null;
            if (stored && allowed.includes(stored)) setValue(stored);
        } catch {
            // storage unavailable
        }
    }, [storageKey, allowed]);

    const update = useCallback(
        (next: T) => {
            setValue(next);
            try {
                window.localStorage.setItem(storageKey, next);
            } catch {
                // storage unavailable
            }
        },
        [storageKey],
    );

    return [value, update] as const;
}

const TYPE_ICON_CLASS = 'size-4 shrink-0 object-contain';

const TYPE_ICONS: Record<string, ReactNode> = {
    app: <Rocket className="size-4 shrink-0 text-muted-foreground" />,
    compose: <Layers className="size-4 shrink-0 text-muted-foreground" />,
    postgres: <PostgresqlIcon className={TYPE_ICON_CLASS} />,
    mysql: <MysqlIcon className={TYPE_ICON_CLASS} />,
    mariadb: <MariadbIcon className={TYPE_ICON_CLASS} />,
    mongodb: <MongodbIcon className={TYPE_ICON_CLASS} />,
    redis: <RedisIcon className={TYPE_ICON_CLASS} />,
    libsql: <LibsqlIcon className={TYPE_ICON_CLASS} />,
};

export function ServiceTypeFilter({ value, onChange }: { value: string[]; onChange: (value: string[]) => void }) {
    const [query, setQuery] = useState('');
    const toggle = (type: string) =>
        onChange(value.includes(type) ? value.filter((v) => v !== type) : [...value, type]);
    const visible = SERVICE_TYPES.filter((type) => type.label.toLowerCase().includes(query.trim().toLowerCase()));

    return (
        <Popover onOpenChange={(open) => !open && setQuery('')}>
            <PopoverTrigger
                render={
                    <ToolbarButton
                        aria-label="Service type"
                        active={value.length > 0}
                        icon={Boxes}
                        label={value.length > 0 ? `Types (${value.length})` : 'All Types'}
                        menu
                    />
                }
            />
            <PopoverContent align="start" className="w-56 min-w-56">
                <div className="relative p-1">
                    <Search className="pointer-events-none absolute top-1/2 left-3.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <input
                        type="search"
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        placeholder="Search types…"
                        aria-label="Search types"
                        className="h-8 w-full rounded-lg border border-border bg-card pr-2 pl-8 text-[13px] outline-none placeholder:text-muted-foreground focus:border-foreground/30"
                    />
                </div>
                {visible.length === 0 && (
                    <p className="px-2.5 py-3 text-center text-xs text-muted-foreground">No matches.</p>
                )}
                {visible.map((type) => {
                    const checked = value.includes(type.value);
                    return (
                        <button
                            key={type.value}
                            type="button"
                            role="menuitemcheckbox"
                            aria-checked={checked}
                            onClick={() => toggle(type.value)}
                            className="flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-left text-[13px] font-medium text-foreground transition-colors hover:bg-muted"
                        >
                            <span
                                className={cn(
                                    'flex size-4 shrink-0 items-center justify-center rounded border transition-colors',
                                    checked ? 'border-primary bg-primary text-primary-foreground' : 'border-border',
                                )}
                            >
                                {checked && <Check className="size-3" />}
                            </span>
                            {TYPE_ICONS[type.value]}
                            <span className="truncate">{type.label}</span>
                        </button>
                    );
                })}
                {value.length > 0 && (
                    <>
                        <div className="my-1 h-px bg-border/60" />
                        <button
                            type="button"
                            onClick={() => onChange([])}
                            className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                        >
                            <X className="size-3.5" />
                            Clear types
                        </button>
                    </>
                )}
            </PopoverContent>
        </Popover>
    );
}

interface ServerOption {
    id: number;
    name: string;
    host: string;
    is_local?: boolean | null;
    os_info?: string | null;
}

export function ServerFilter({
    value,
    onChange,
    servers,
}: {
    value: string;
    onChange: (value: string) => void;
    servers: ServerOption[];
}) {
    return (
        <ToolbarMenu
            title="Server"
            icon={Server}
            searchable
            active={value !== 'all'}
            value={value}
            onChange={onChange}
            options={[
                {
                    value: 'all',
                    label: 'All Servers',
                    icon: <Globe className="size-3.5 text-muted-foreground" />,
                },
                {
                    value: 'none',
                    label: 'Unassigned',
                    icon: <CircleSlash className="size-3.5 text-muted-foreground" />,
                },
                ...servers.map(serverOption),
            ]}
        />
    );
}

export function StatusFilter({ value, onChange }: { value: string; onChange: (value: string) => void }) {
    return (
        <ToolbarMenu
            title="Status"
            icon={Activity}
            searchable={false}
            active={value !== 'all'}
            value={value}
            onChange={onChange}
            options={[
                {
                    value: 'all',
                    label: 'All Status',
                    icon: <Activity className="size-3.5 text-muted-foreground" />,
                },
                dotOption('running', 'Running', 'success'),
                dotOption('stopped', 'Stopped', 'muted'),
            ]}
        />
    );
}

const SORT_ICONS: Record<ServiceSort, ReactNode> = {
    newest: <CalendarArrowDown className="size-3.5 text-muted-foreground" />,
    oldest: <CalendarArrowUp className="size-3.5 text-muted-foreground" />,
    'name-asc': <ArrowDownAZ className="size-3.5 text-muted-foreground" />,
    'name-desc': <ArrowUpZA className="size-3.5 text-muted-foreground" />,
    type: <Boxes className="size-3.5 text-muted-foreground" />,
};

export function SortFilter({ value, onChange }: { value: ServiceSort; onChange: (value: ServiceSort) => void }) {
    return (
        <ToolbarMenu
            title="Sort"
            icon={ArrowUpDown}
            searchable={false}
            value={value}
            onChange={onChange}
            options={SORT_OPTIONS.map((option) => ({
                ...option,
                icon: SORT_ICONS[option.value],
            }))}
        />
    );
}

export type BulkAction = 'deploy' | 'restart' | 'stop' | 'delete';

const BULK_BUTTON =
    'inline-flex h-7 cursor-pointer items-center gap-1.5 rounded-full px-2.5 text-xs font-medium whitespace-nowrap transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/40';

export function BulkActionsBar({
    count,
    total,
    onSelectAll,
    onClear,
    onAction,
}: {
    count: number;
    total: number;
    onSelectAll: () => void;
    onClear: () => void;
    onAction: (action: BulkAction) => void;
}) {
    useEffect(() => {
        const onKey = (e: KeyboardEvent) => {
            const target = e.target as HTMLElement | null;
            if (e.key === 'Escape' && !target?.closest('input, textarea, [role="dialog"]')) onClear();
        };
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, [onClear]);

    const action = (Icon: typeof Rocket, label: string, kind: BulkAction) => (
        <button
            type="button"
            onClick={() => onAction(kind)}
            className={cn(BULK_BUTTON, 'text-foreground hover:bg-muted')}
        >
            <Icon className="size-3.5" />
            <span className="hidden sm:inline">{label}</span>
            <span className="sr-only sm:hidden">{label}</span>
        </button>
    );

    return (
        <div className="pointer-events-none sticky bottom-5 z-40 mt-auto -mb-6 flex h-0 shrink-0 justify-center">
            <div
                role="toolbar"
                aria-label="Bulk actions"
                className="pointer-events-auto absolute bottom-0 flex max-w-full animate-in items-center gap-0.5 rounded-full border border-border bg-popover/95 p-1 text-popover-foreground shadow-lg backdrop-blur-md duration-200 fade-in slide-in-from-bottom-2"
            >
                <button
                    type="button"
                    onClick={onClear}
                    aria-label="Clear selection"
                    title="Clear selection (Esc)"
                    className="flex size-7 cursor-pointer items-center justify-center rounded-full text-muted-foreground transition-colors outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40"
                >
                    <X className="size-3.5" />
                </button>
                <span className="pr-2 pl-1 text-xs font-medium whitespace-nowrap text-foreground tabular-nums">
                    {count} selected
                </span>
                {count < total && (
                    <button
                        type="button"
                        onClick={onSelectAll}
                        className={cn(BULK_BUTTON, 'text-muted-foreground hover:bg-muted hover:text-foreground')}
                    >
                        All {total}
                    </button>
                )}
                <span className="mx-1 h-4 w-px bg-border" />
                {action(Rocket, 'Deploy', 'deploy')}
                {action(RefreshCw, 'Restart', 'restart')}
                {action(Square, 'Stop', 'stop')}
                <button
                    type="button"
                    onClick={() => onAction('delete')}
                    aria-label="Delete"
                    title="Delete"
                    className={cn(BULK_BUTTON, 'w-7 justify-center px-0 text-destructive hover:bg-destructive/10')}
                >
                    <Trash2 className="size-3.5" />
                </button>
            </div>
        </div>
    );
}
