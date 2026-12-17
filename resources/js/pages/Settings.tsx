import { Head, Link } from '@inertiajs/react';
import {
    Bell,
    Box,
    Boxes,
    Calendar,
    CalendarClock,
    Check,
    ChevronDown,
    ChevronUp,
    ClipboardList,
    Clock,
    Copy,
    DatabaseBackup,
    Download,
    FolderGit2,
    History,
    Infinity as InfinityIcon,
    KeyRound,
    Layers,
    type LucideIcon,
    Mail,
    Network,
    Rocket,
    Server,
    Shield,
    ShieldCheck,
    User as UserIcon,
    Users,
} from 'lucide-react';
import { type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { AccountForms, type AccountUser } from '../components/account/AccountForms';
import { PanelSwarmCard } from '../components/settings/PanelSwarmCard';
import { DataTable, TableFooter, Td, Th, Tr, usePagination } from '../components/ui/table';
import {
    ListRegion,
    SectionHeader,
    Toolbar,
    ToolbarMenu,
    ToolbarSearch,
    FilterMenu,
    ClearFilters,
} from '../components/ListKit';
import { UserAvatar } from '../components/shared/UserAvatar';
import { Button } from '../components/ui/button';
import { SearchSelect } from '../components/ui/search-select';
import { JsonCode } from '../components/shared/JsonCode';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { copyText } from '../lib/clipboard';
import { ServiceIcon, type ServiceIconSource } from '../components/shared/ServiceIcon';
import { allOption, iconOption } from '../components/shared/OptionIcons';

interface AuditLogItem {
    id: number;
    user_id: number | null;
    user_email: string;
    action: string;
    category: string;
    resource_type: string;
    resource_name: string | null;
    ip_address: string | null;
    metadata: string | null;
    created_at: string;
}

type AuditService = ServiceIconSource & { name: string };

/** The audited name, with the service's icon. Deleted services get one guessed from the name. */
function TargetName({ entry, services }: { entry: AuditLogItem; services: AuditService[] }) {
    if (entry.resource_type !== 'service' || !entry.resource_name) return entry.resource_name ?? '—';
    const service = services.find((s) => s.name === entry.resource_name);
    return (
        <span className="inline-flex max-w-full items-center gap-1.5 align-middle">
            <ServiceIcon service={service ?? { kind: 'app', name: entry.resource_name }} className="size-4" />
            <span className="truncate">{entry.resource_name}</span>
        </span>
    );
}

function ResourceType({ type }: { type: string }) {
    const meta = resourceMeta(type);
    const Icon = meta.icon;
    return (
        <>
            <Icon className="size-3.5 shrink-0 text-muted-foreground" />
            <span className="truncate text-muted-foreground">{meta.label}</span>
        </>
    );
}

type TabId = 'account' | 'audit';
type PeriodKey = 'all' | '24h' | '7d' | '30d';

const PERIOD_LABELS: Record<PeriodKey, string> = {
    all: 'All time',
    '24h': 'Last 24 hours',
    '7d': 'Last 7 days',
    '30d': 'Last 30 days',
};

function periodCutoffMs(period: PeriodKey): number {
    const now = Date.now();
    if (period === '24h') return now - 24 * 60 * 60 * 1000;
    if (period === '7d') return now - 7 * 24 * 60 * 60 * 1000;
    if (period === '30d') return now - 30 * 24 * 60 * 60 * 1000;
    return 0;
}

function formatWhen(iso: string): string {
    const date = new Date(iso);
    const diff = Date.now() - date.getTime();
    if (diff < 60_000) return 'Just now';
    if (diff < 3_600_000) return `${Math.floor(diff / 60_000)}m ago`;
    if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)}h ago`;
    return date.toLocaleString(undefined, { day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit' });
}

const ACTION_LABELS: Record<string, string> = {
    'account.profile_updated': 'Updated account profile',
    'account.password_changed': 'Changed account password',
    'auth.registered': 'Registered account',
    'project.created': 'Created project',
    'project.updated': 'Updated project',
    'project.deleted': 'Deleted project',
    'environment.created': 'Created environment',
    'environment.deleted': 'Deleted environment',
    'service.created': 'Created service',
    'service.updated': 'Updated service',
    'service.stopped': 'Stopped service',
    'service.restarted': 'Restarted service',
    'service.deleted': 'Deleted service',
    'service.backup_created': 'Created service backup',
    'service.backup_deleted': 'Deleted service backup',
    'service.backup_run': 'Ran service backup',
    'service.backup_restored': 'Restored service backup',
    'service.deployments_cleared': 'Cleared service deployments',
    'service.domain_added': 'Added service domain',
    'service.domain_updated': 'Updated service domain',
    'service.domain_deleted': 'Deleted service domain',
    'service.mount_added': 'Added service mount',
    'service.mount_updated': 'Updated service mount',
    'service.mount_deleted': 'Deleted service mount',
    'service.port_added': 'Added service port',
    'service.port_deleted': 'Deleted service port',
    'service.redirect_added': 'Added service redirect',
    'service.redirect_updated': 'Updated service redirect',
    'service.redirect_deleted': 'Deleted service redirect',
    'service.webhook_rotated': 'Rotated service webhook',
    'deployment.triggered': 'Triggered deployment',
    'deployment.rolled_back': 'Rolled back deployment',
    'api_token.created': 'Created API token',
    'api_token.revoked': 'Revoked API token',
    'schedule.cancelled': 'Cancelled schedule run',
    'server.created': 'Added remote server',
    'server.updated': 'Updated remote server',
    'server.deleted': 'Deleted remote server',
    'server.setup': 'Server setup',
    'server.command': 'Ran server command',
    'server.agent_update': 'Updated server agent',
    'server.agent_removed': 'Removed server agent',
    'ssh_key.created': 'Added SSH key',
    'ssh_key.deleted': 'Deleted SSH key',
    'certificate.created': 'Created certificate',
    'certificate.updated': 'Updated certificate',
    'certificate.renewed': 'Renewed certificate',
    'certificate.deleted': 'Deleted certificate',
    'schedule.created': 'Created schedule',
    'schedule.executed': 'Executed schedule',
    'schedule.deleted': 'Deleted schedule',
    'infra.proxy_applied': 'Applied proxy config',
    'infra.proxy_config_updated': 'Updated proxy config',
    'infra.proxy_restarted': 'Restarted proxy',
    'infra.proxy_started': 'Started proxy',
    'infra.proxy_stopped': 'Stopped proxy',
    'infra.traefik_file_updated': 'Updated Traefik file',
    'notification.channel_created': 'Added notification channel',
    'panel.backup_updated': 'Updated panel backup',
    'panel.backup_run': 'Ran panel backup',
};

function humanizeAction(action: string): { label: string; dot: string } {
    const label = ACTION_LABELS[action] ?? action.replace(/[._]/g, ' ').replace(/^./, (c) => c.toUpperCase());
    const verb = action.split(/[._]/).pop() ?? '';
    let dot = 'bg-emerald-500';
    if (/deleted|removed|revoked/.test(verb)) dot = 'bg-rose-500';
    else if (/updated|restarted|renewed|rotated|applied|executed|run|command|setup|changed|triggered|back/.test(verb))
        dot = 'bg-sky-500';
    else if (/stopped|cleared/.test(verb)) dot = 'bg-amber-500';
    if (action === 'account.password_changed') dot = 'bg-amber-500';
    return { label, dot };
}

const RESOURCE_META: Record<string, { label: string; icon: LucideIcon }> = {
    server: { label: 'Server', icon: Server },
    user: { label: 'User', icon: UserIcon },
    account: { label: 'Account', icon: UserIcon },
    service: { label: 'Service', icon: Box },
    project: { label: 'Project', icon: FolderGit2 },
    environment: { label: 'Environment', icon: Layers },
    deployment: { label: 'Deployment', icon: Rocket },
    ssh_key: { label: 'SSH key', icon: KeyRound },
    certificate: { label: 'Certificate', icon: Shield },
    api_token: { label: 'API token', icon: KeyRound },
    schedule: { label: 'Schedule', icon: Calendar },
    notification: { label: 'Notification', icon: Bell },
    infra: { label: 'Proxy', icon: Network },
};

function resourceMeta(type: string): { label: string; icon: LucideIcon } {
    return (
        RESOURCE_META[type] ?? {
            label: type.replace(/[._]/g, ' ').replace(/^./, (c) => c.toUpperCase()),
            icon: Layers,
        }
    );
}

function parseMetadata(metadata: string | null): unknown {
    if (!metadata) return null;
    try {
        return JSON.parse(metadata);
    } catch {
        return metadata;
    }
}

function formatAge(iso: string): string {
    const days = Math.floor((Date.now() - new Date(iso).getTime()) / 86_400_000);
    return days < 1 ? formatWhen(iso) : `${days}d ago`;
}

const TONES: Record<string, string> = {
    'bg-emerald-500': 'bg-emerald-500/10 text-emerald-600 ring-emerald-500/20 dark:text-emerald-400',
    'bg-rose-500': 'bg-rose-500/10 text-rose-600 ring-rose-500/20 dark:text-rose-400',
    'bg-sky-500': 'bg-sky-500/10 text-sky-600 ring-sky-500/20 dark:text-sky-400',
    'bg-amber-500': 'bg-amber-500/10 text-amber-600 ring-amber-500/20 dark:text-amber-400',
};

function CopyButton({ text, label, className }: { text: string; label: string; className?: string }) {
    const [copied, setCopied] = useState(false);
    useEffect(() => {
        if (!copied) return;
        const t = setTimeout(() => setCopied(false), 1500);
        return () => clearTimeout(t);
    }, [copied]);
    return (
        <button
            type="button"
            aria-label={label}
            title={label}
            onClick={async () => {
                if (await copyText(text)) setCopied(true);
            }}
            className={`inline-flex size-5 shrink-0 items-center justify-center rounded text-muted-foreground transition-colors hover:bg-muted hover:text-foreground ${className ?? ''}`}
        >
            {copied ? <Check className="size-3 text-emerald-500" /> : <Copy className="size-3" />}
        </button>
    );
}

function Field({ label, children, wide }: { label: string; children: ReactNode; wide?: boolean }) {
    return (
        <div className={`min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2.5 ${wide ? 'col-span-2' : ''}`}>
            <div className="mb-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase">{label}</div>
            <div className="flex min-w-0 items-center gap-2 text-[13px] text-foreground">{children}</div>
        </div>
    );
}

function isScalar(value: unknown): value is string | number | boolean {
    return ['string', 'number', 'boolean'].includes(typeof value);
}

function AuditEventSheet({
    event,
    events,
    services,
    actorAvatar,
    actorEmail,
    onSelect,
    onClose,
}: {
    event: AuditLogItem | null;
    events: AuditLogItem[];
    services: AuditService[];
    actorAvatar: string | null;
    actorEmail: string;
    onSelect: (event: AuditLogItem) => void;
    onClose: () => void;
}) {
    // Keep the last event while the sheet animates closed.
    const shown = useRef<AuditLogItem | null>(null);
    if (event) shown.current = event;
    const entry = shown.current;

    const renderContent = (entry: AuditLogItem) => {
        const info = humanizeAction(entry.action);
        const resource = resourceMeta(entry.resource_type);
        const ResourceIcon = resource.icon;
        const metadata = parseMetadata(entry.metadata);
        const payload = JSON.stringify({ ...entry, metadata }, null, 2);
        const details =
            metadata && typeof metadata === 'object' && !Array.isArray(metadata)
                ? Object.entries(metadata as Record<string, unknown>).filter(([, v]) => isScalar(v))
                : [];
        const index = events.findIndex((e) => e.id === entry.id);
        const prev = index > 0 ? events[index - 1] : null;
        const next = index >= 0 && index < events.length - 1 ? events[index + 1] : null;
        const created = new Date(entry.created_at);

        return (
            <SheetContent side="right" className="sm:data-[side=right]:max-w-[560px]">
                <SheetHeader className="gap-3 pr-14">
                    <div className="flex items-center gap-3">
                        <span
                            className={`flex size-10 shrink-0 items-center justify-center rounded-xl ring-1 ring-inset ${TONES[info.dot]}`}
                        >
                            <ResourceIcon className="size-5" />
                        </span>
                        <div className="min-w-0">
                            <SheetTitle className="truncate text-[17px] leading-snug">{info.label}</SheetTitle>
                            <SheetDescription className="mt-0.5 flex items-center gap-1.5 tabular-nums">
                                <Clock className="size-3" />
                                {formatAge(entry.created_at)}
                                <span aria-hidden>·</span>
                                <time dateTime={entry.created_at}>
                                    {created.toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'medium' })}
                                </time>
                            </SheetDescription>
                        </div>
                    </div>
                    <span className="inline-flex max-w-full items-center gap-1.5 self-start rounded-md border border-border bg-muted/50 py-0.5 pr-0.5 pl-2">
                        <span className={`size-1.5 shrink-0 rounded-full ${info.dot}`} />
                        <code className="truncate font-mono text-[11px] text-muted-foreground">{entry.action}</code>
                        <CopyButton text={entry.action} label="Copy action key" />
                    </span>
                </SheetHeader>

                <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-5">
                    <section className="grid grid-cols-2 gap-2.5">
                        <Field label="Actor" wide>
                            {entry.user_email ? (
                                <>
                                    <UserAvatar
                                        avatar={entry.user_email === actorEmail ? actorAvatar : null}
                                        size="sm"
                                    />
                                    <span className="truncate font-medium">{entry.user_email}</span>
                                </>
                            ) : (
                                <>
                                    <span className="flex size-6 items-center justify-center rounded-full bg-muted">
                                        <Shield className="size-3.5 text-muted-foreground" />
                                    </span>
                                    <span className="font-medium">System</span>
                                </>
                            )}
                        </Field>
                        <Field label="Resource" wide>
                            <span className="inline-flex shrink-0 items-center gap-1 rounded-md border border-border bg-background px-1.5 py-0.5 text-xs text-muted-foreground">
                                <ResourceIcon className="size-3" />
                                {resource.label}
                            </span>
                            <span className="min-w-0 truncate font-medium">
                                {entry.resource_name ? (
                                    <TargetName entry={entry} services={services} />
                                ) : (
                                    <span className="text-muted-foreground">—</span>
                                )}
                            </span>
                        </Field>
                        <Field label="Category">
                            <span className="capitalize">{entry.category}</span>
                        </Field>
                        <Field label="IP address">
                            {entry.ip_address ? (
                                <>
                                    <span className="truncate font-mono text-xs">{entry.ip_address}</span>
                                    <CopyButton text={entry.ip_address} label="Copy IP address" />
                                </>
                            ) : (
                                <span className="text-muted-foreground">—</span>
                            )}
                        </Field>
                        <Field label="Event ID" wide>
                            <span className="font-mono text-xs tabular-nums">#{entry.id}</span>
                            <CopyButton text={String(entry.id)} label="Copy event ID" />
                        </Field>
                    </section>

                    {details.length > 0 && (
                        <section>
                            <h3 className="mb-2 text-xs font-medium text-muted-foreground">Details</h3>
                            <dl className="divide-y divide-border overflow-hidden rounded-lg border border-border">
                                {details.map(([key, value]) => (
                                    <div
                                        key={key}
                                        className="grid grid-cols-[120px_minmax(0,1fr)] items-baseline gap-3 px-3 py-2 text-[13px]"
                                    >
                                        <dt className="truncate font-mono text-xs text-muted-foreground">{key}</dt>
                                        <dd className="min-w-0 break-words text-foreground">{String(value)}</dd>
                                    </div>
                                ))}
                            </dl>
                        </section>
                    )}

                    <section>
                        <div className="overflow-hidden rounded-lg border border-border">
                            <div className="flex items-center justify-between border-b border-border bg-muted/40 py-1.5 pr-1.5 pl-3">
                                <h3 className="text-xs font-medium text-muted-foreground">
                                    Event payload <span className="font-mono">JSON</span>
                                </h3>
                                <CopyJson text={payload} />
                            </div>
                            <JsonCode value={payload} className="max-h-[360px]" />
                        </div>
                    </section>
                </div>

                <SheetFooter className="justify-between">
                    <div className="flex items-center gap-1.5">
                        <Button
                            type="button"
                            variant="outline"
                            size="icon-sm"
                            disabled={!prev}
                            onClick={() => prev && onSelect(prev)}
                            aria-label="Newer event"
                        >
                            <ChevronUp />
                        </Button>
                        <Button
                            type="button"
                            variant="outline"
                            size="icon-sm"
                            disabled={!next}
                            onClick={() => next && onSelect(next)}
                            aria-label="Older event"
                        >
                            <ChevronDown />
                        </Button>
                        {index >= 0 && (
                            <span className="ml-1 text-xs text-muted-foreground tabular-nums">
                                {index + 1} of {events.length}
                            </span>
                        )}
                    </div>
                </SheetFooter>
            </SheetContent>
        );
    };

    return (
        <Sheet open={event !== null} onOpenChange={(open) => !open && onClose()}>
            {entry && renderContent(entry)}
        </Sheet>
    );
}

function CopyJson({ text }: { text: string }) {
    const [copied, setCopied] = useState(false);
    useEffect(() => {
        if (!copied) return;
        const t = setTimeout(() => setCopied(false), 1500);
        return () => clearTimeout(t);
    }, [copied]);
    return (
        <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={async () => {
                if (await copyText(text)) setCopied(true);
            }}
        >
            {copied ? <Check className="text-emerald-500" /> : <Copy />}
            {copied ? 'Copied' : 'Copy JSON'}
        </Button>
    );
}

const PANEL_LINKS = [
    {
        href: '/settings/panel-backup',
        title: 'Panel Backup',
        description: 'Schedule encrypted backups of this panel.',
        icon: DatabaseBackup,
    },
    {
        href: '/mail-providers',
        title: 'Mail Providers (legacy)',
        description: 'Not used to send alerts. Email alerts are set up under Notifications.',
        icon: Mail,
    },
];

export default function Settings({
    user,
    auditLogs,
    auditServices,
    initialTab = 'account',
    panelOnSwarm = false,
}: {
    user: AccountUser;
    auditLogs: AuditLogItem[];
    auditServices: AuditService[];
    initialTab?: TabId;
    panelOnSwarm?: boolean;
}) {
    const [tab, setTab] = useState<TabId>(initialTab);
    useEffect(() => {
        setTab(initialTab);
    }, [initialTab]);

    // Audit filters
    const [search, setSearch] = useState('');
    const [category, setCategory] = useState<string>('all');
    const [actor, setActor] = useState<string>('all');
    const [resource, setResource] = useState('all');
    const [period, setPeriod] = useState<PeriodKey>('all');
    const [selectedEvent, setSelectedEvent] = useState<AuditLogItem | null>(null);

    const categoryCounts = useMemo(() => {
        const counts: Record<string, number> = {
            all: auditLogs.length,
            access: 0,
            deployments: 0,
            infrastructure: 0,
            settings: 0,
        };
        for (const row of auditLogs) {
            const cat = row.category || 'settings';
            counts[cat] = (counts[cat] ?? 0) + 1;
        }
        return counts;
    }, [auditLogs]);

    const actors = useMemo(() => {
        const seen = new Map<string, number>();
        for (const row of auditLogs) {
            const who = row.user_email || 'System';
            seen.set(who, (seen.get(who) ?? 0) + 1);
        }
        return [...seen.entries()].sort((a, b) => b[1] - a[1]);
    }, [auditLogs]);

    const filteredLogs = useMemo(() => {
        const cutoff = periodCutoffMs(period);
        const q = search.trim().toLowerCase();
        return auditLogs.filter((e) => {
            if (cutoff > 0 && new Date(e.created_at).getTime() < cutoff) return false;
            if (actor !== 'all' && (e.user_email || 'System') !== actor) return false;
            if (category !== 'all' && e.category !== category) return false;
            if (resource !== 'all' && e.resource_type !== resource) return false;
            if (!q) return true;
            const hay =
                `${e.user_email} ${e.action} ${e.resource_type} ${e.resource_name ?? ''} ${e.metadata ?? ''}`.toLowerCase();
            return hay.includes(q);
        });
    }, [auditLogs, search, actor, category, period, resource]);

    const resourceTypes = [...new Set(auditLogs.map((e) => e.resource_type))].sort();

    const auditPagination = usePagination(filteredLogs, 'audit-logs');

    const passwordChangedAt = auditLogs.find(
        (e) => e.action === 'account.password_changed' && e.user_id === user.id,
    )?.created_at;

    return (
        <>
            <Head title={tab === 'audit' ? 'Audit Log' : 'Account'} />

            {tab === 'account' ? (
                <div className="flex w-full shrink-0 flex-col gap-6">
                    <SectionHeader title="Account" description="Manage your profile and how you sign in." />

                    <div className="pb-6">
                        <AccountForms user={user} passwordChangedAt={passwordChangedAt} />

                        <PanelSwarmCard enabled={panelOnSwarm} />

                        <div className="mt-6 grid gap-3 sm:grid-cols-2">
                            {PANEL_LINKS.map(({ href, title, description, icon: Icon }) => (
                                <Link
                                    key={href}
                                    href={href}
                                    className="flex items-start gap-3 rounded-xl border bg-card p-4 transition-colors hover:border-foreground/30"
                                >
                                    <Icon className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
                                    <span>
                                        <span className="block text-sm font-medium text-foreground">{title}</span>
                                        <span className="mt-0.5 block text-xs text-muted-foreground">
                                            {description}
                                        </span>
                                    </span>
                                </Link>
                            ))}
                        </div>
                    </div>
                </div>
            ) : (
                <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-5">
                    <SectionHeader
                        title="Audit Log"
                        description="Chronological record of account, security, and operational actions."
                        action={
                            <a
                                href="/settings/audit/export"
                                className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-border bg-card px-3 text-xs font-medium text-foreground transition-colors hover:bg-muted"
                            >
                                <Download className="size-3.5" />
                                Export CSV
                            </a>
                        }
                    />

                    <Toolbar
                        action={
                            <>
                                <SearchSelect
                                    searchable
                                    variant="toolbar"
                                    aria-label="Filter by actor"
                                    searchPlaceholder="Search actors…"
                                    active={actor !== 'all'}
                                    value={actor}
                                    onValueChange={setActor}
                                    options={[
                                        allOption('all', 'Anyone', Users),
                                        ...actors.map(([who, n]) => iconOption(who, `${who} (${n})`, UserIcon)),
                                    ]}
                                />
                                <ToolbarMenu
                                    icon={Clock}
                                    title="Period"
                                    active={period !== 'all'}
                                    value={period}
                                    onChange={setPeriod}
                                    options={Object.entries(PERIOD_LABELS).map(([value, label]) =>
                                        iconOption(
                                            value as PeriodKey,
                                            label,
                                            value === 'all' ? InfinityIcon : CalendarClock,
                                        ),
                                    )}
                                />
                            </>
                        }
                    >
                        <ToolbarSearch value={search} onChange={setSearch} placeholder="Search events" />
                        <FilterMenu
                            title="Category"
                            value={category}
                            onChange={setCategory}
                            options={(
                                [
                                    ['all', 'All', Layers],
                                    ['access', 'Access', ShieldCheck],
                                    ['deployments', 'Deployments', Rocket],
                                    ['infrastructure', 'Infrastructure', Server],
                                    ['settings', 'Settings', ClipboardList],
                                ] as const
                            ).map(([value, label, CIcon]) => ({
                                value: value as string,
                                label: `${label} (${categoryCounts[value] ?? 0})`,
                                icon: <CIcon className="size-4 shrink-0 text-muted-foreground" />,
                            }))}
                        />
                        <FilterMenu
                            searchable
                            title="Resource"
                            value={resource}
                            onChange={setResource}
                            options={[
                                allOption('all', 'All resources', Boxes),
                                ...resourceTypes.map((type) => {
                                    const { label, icon: ResourceIcon } = resourceMeta(type);
                                    return {
                                        value: type,
                                        label,
                                        icon: <ResourceIcon className="size-4 shrink-0 text-muted-foreground" />,
                                    };
                                }),
                            ]}
                        />
                        {(search ||
                            actor !== 'all' ||
                            category !== 'all' ||
                            period !== 'all' ||
                            resource !== 'all') && (
                            <ClearFilters
                                onClick={() => {
                                    setSearch('');
                                    setActor('all');
                                    setCategory('all');
                                    setPeriod('all');
                                    setResource('all');
                                }}
                            />
                        )}
                    </Toolbar>

                    <ListRegion>
                        {filteredLogs.length === 0 ? (
                            <div className="flex flex-col items-center justify-center rounded-xl border bg-card px-6 py-20 text-center">
                                <History className="mb-3 size-8 text-muted-foreground/45" />
                                <p className="text-sm font-medium text-foreground">
                                    {auditLogs.length === 0 ? 'Nothing recorded yet' : 'No events match your filters'}
                                </p>
                                <p className="mt-1 max-w-sm text-xs text-muted-foreground">
                                    Actions taken in this panel appear here as a history.
                                </p>
                            </div>
                        ) : (
                            <DataTable
                                storageKey="audit-log"
                                head={
                                    <>
                                        <Th first width={240}>
                                            Actor
                                        </Th>
                                        <Th width={200}>Action</Th>
                                        <Th width={150} className="max-md:hidden">
                                            Resource
                                        </Th>
                                        <Th width={260} className="max-sm:hidden">
                                            Target
                                        </Th>
                                        <Th width={120} className="max-sm:hidden">
                                            Category
                                        </Th>
                                        <Th width={150} align="right">
                                            When
                                        </Th>
                                    </>
                                }
                                footer={
                                    <TableFooter
                                        page={auditPagination.page}
                                        pageSize={auditPagination.pageSize}
                                        total={auditPagination.total}
                                        totalPages={auditPagination.totalPages}
                                        onPageChange={auditPagination.setPage}
                                        onPageSizeChange={auditPagination.setPageSize}
                                        itemLabel={auditPagination.total === 1 ? 'event' : 'events'}
                                    />
                                }
                            >
                                {auditPagination.paged.map((ev) => {
                                    const info = humanizeAction(ev.action);
                                    return (
                                        <Tr key={ev.id} onClick={() => setSelectedEvent(ev)}>
                                            <Td first>
                                                <UserAvatar
                                                    avatar={ev.user_email === user.email ? user.avatar : null}
                                                />
                                                <span className="truncate">{ev.user_email}</span>
                                            </Td>
                                            <Td>
                                                <span className={`size-1.5 shrink-0 rounded-full ${info.dot}`} />
                                                <span className="truncate font-medium">{info.label}</span>
                                            </Td>
                                            <Td className="max-md:hidden">
                                                <ResourceType type={ev.resource_type} />
                                            </Td>
                                            <Td className="max-sm:hidden">
                                                <span className="truncate font-medium text-foreground">
                                                    <TargetName entry={ev} services={auditServices} />
                                                </span>
                                            </Td>
                                            <Td className="max-sm:hidden">
                                                <span className="rounded-full border border-border/70 px-2 py-0.5 text-[11px] font-medium text-muted-foreground capitalize">
                                                    {ev.category}
                                                </span>
                                            </Td>
                                            <Td align="right" muted>
                                                <span title={new Date(ev.created_at).toLocaleString()}>
                                                    {formatWhen(ev.created_at)}
                                                </span>
                                            </Td>
                                        </Tr>
                                    );
                                })}
                            </DataTable>
                        )}
                    </ListRegion>
                </div>
            )}

            <AuditEventSheet
                event={selectedEvent}
                events={filteredLogs}
                services={auditServices}
                actorAvatar={user.avatar ?? null}
                actorEmail={user.email}
                onSelect={setSelectedEvent}
                onClose={() => setSelectedEvent(null)}
            />
        </>
    );
}
