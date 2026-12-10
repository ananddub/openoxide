import { router } from '@inertiajs/react';
import {
    ArrowUpDown,
    Check,
    Copy,
    Edit2,
    ExternalLink,
    Globe,
    Loader2,
    MoreHorizontal,
    Plus,
    RefreshCw,
    Search,
    ShieldCheck,
    Trash2,
} from 'lucide-react';
import { type ReactNode, useMemo, useState } from 'react';
import { toast } from '../../lib/toast';
import { SectionHeader, Toolbar, ToolbarSearch, ViewCard, ViewToggle } from '../ListKit';
import { deleteDomain, type DomainValidation, DomainSheet } from './DomainSheet';
import { csrfToken } from '../../lib/csrfToken';
import { cn } from '../../lib/utils';
import { ListEmpty } from './SettingsSheet';
import { Button } from '../ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../ui/dropdown';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../ui/select';
import { type ServerItem, type ServiceDetail, type ServiceDomainItem } from './types';
import { copyText } from '../../lib/clipboard';
import {
    DataTable,
    PaginationFooter,
    Th,
    Tr,
    Td,
    usePagination,
    CellTitle,
    CellIcon,
    RowActions,
    RowAction,
} from '../ui/table';

type TlsFilter = 'all' | 'https' | 'http';

function buildDomainUrl(d: ServiceDomainItem): string {
    const path = d.path && d.path !== '/' ? d.path : '';
    return `${d.https ? 'https' : 'http'}://${d.host}${path}`;
}

function certLabel(cert: string): string {
    const c = (cert || 'none').toUpperCase();
    if (c === 'LETSENCRYPT') return "Let's Encrypt";
    if (c === 'CUSTOM') return 'Custom resolver';
    return 'Manual/default TLS';
}

function Chip({ children }: { children: ReactNode }) {
    return (
        <span className="shrink-0 rounded-md bg-foreground/[0.05] px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
            {children}
        </span>
    );
}

function DomainChips({ domain }: { domain: ServiceDomainItem }) {
    return (
        <>
            {domain.service_name && <Chip>{domain.service_name}</Chip>}
            <Chip>
                <span className={domain.https ? 'text-emerald-700 dark:text-emerald-400' : 'text-muted-foreground'}>
                    {domain.https ? 'HTTPS' : 'HTTP'}
                </span>
            </Chip>
            {domain.https && <Chip>{certLabel(domain.certificate_type)}</Chip>}
        </>
    );
}

function validationLabel(v: DomainValidation): string {
    if (v.valid) return 'Valid';
    return v.resolved_ips.length === 0 ? 'Unresolved' : 'DNS mismatch';
}

function ValidationBadge({ validation }: { validation: DomainValidation }) {
    const detail = validation.resolved_ips.length
        ? `${validation.message} Resolved: ${validation.resolved_ips.join(', ')}${validation.expected_ip ? ` · Expected: ${validation.expected_ip}` : ''}`
        : validation.message;
    return (
        <span
            role="status"
            title={detail}
            className={cn(
                'inline-flex max-w-full shrink-0 items-center gap-1 rounded-md px-1.5 py-0.5 text-[10px] font-medium',
                validation.valid
                    ? 'bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
                    : 'bg-amber-500/10 text-amber-700 dark:text-amber-400',
            )}
        >
            {validationLabel(validation)}
            {!validation.valid && validation.resolved_ips.length > 0 && (
                <span className="truncate font-mono">
                    {validation.resolved_ips[0]}
                    {validation.expected_ip ? ` ≠ ${validation.expected_ip}` : ''}
                </span>
            )}
        </span>
    );
}

function DomainCardItem({
    domain,
    onEdit,
    onDelete,
}: {
    domain: ServiceDomainItem;
    onEdit: () => void;
    onDelete: () => void;
}) {
    const url = buildDomainUrl(domain);
    const [copied, setCopied] = useState(false);

    const copyUrl = async () => {
        if (!(await copyText(url))) return;
        setCopied(true);
        toast.success('URL copied');
        setTimeout(() => setCopied(false), 1500);
    };

    return (
        <ViewCard>
            <div className="flex items-start justify-between gap-2.5">
                <div className="flex min-w-0 items-center gap-3">
                    <div className="flex size-8 shrink-0 items-center justify-center rounded-md border border-border">
                        <Globe className="size-4 text-muted-foreground" />
                    </div>
                    <div className="flex min-w-0 flex-col">
                        <a
                            href={url}
                            target="_blank"
                            rel="noreferrer"
                            className="flex min-w-0 items-center gap-1 font-mono text-sm font-semibold text-foreground hover:underline"
                        >
                            <span className="truncate">{domain.host}</span>
                            <ExternalLink className="size-3 shrink-0 text-muted-foreground" />
                        </a>
                        <span className="mt-0.5 truncate font-mono text-xs text-muted-foreground">
                            {domain.path || '/'} · port {domain.port || 80}
                        </span>
                    </div>
                </div>

                <DropdownMenu>
                    <DropdownMenuTrigger
                        render={
                            <Button
                                type="button"
                                variant="ghost"
                                size="icon"
                                aria-label={`Domain ${domain.host} actions`}
                                className="size-7 rounded-md text-muted-foreground hover:bg-muted/80 hover:text-foreground"
                            />
                        }
                    >
                        <MoreHorizontal className="size-4" />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-44">
                        <DropdownMenuItem
                            className="cursor-pointer gap-2"
                            onClick={() => window.open(url, '_blank', 'noopener,noreferrer')}
                        >
                            <ExternalLink className="size-3.5" /> Open URL
                        </DropdownMenuItem>
                        <DropdownMenuItem className="cursor-pointer gap-2" onClick={copyUrl}>
                            {copied ? (
                                <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                            ) : (
                                <Copy className="size-3.5" />
                            )}
                            {copied ? 'Copied!' : 'Copy URL'}
                        </DropdownMenuItem>
                        <DropdownMenuItem className="cursor-pointer gap-2" onClick={onEdit}>
                            <Edit2 className="size-3.5" /> Edit route
                        </DropdownMenuItem>
                        <DropdownMenuSeparator />
                        <DropdownMenuItem
                            className="cursor-pointer gap-2 text-destructive focus:text-destructive"
                            onClick={onDelete}
                        >
                            <Trash2 className="size-3.5" /> Delete domain
                        </DropdownMenuItem>
                    </DropdownMenuContent>
                </DropdownMenu>
            </div>

            <div className="flex flex-wrap items-center gap-1.5">
                <DomainChips domain={domain} />
            </div>
        </ViewCard>
    );
}

export function DomainsTab({
    service,
    domains,
    servers,
}: {
    service: ServiceDetail;
    domains: ServiceDomainItem[];
    servers: ServerItem[];
}) {
    const [query, setQuery] = useState('');
    const [tls, setTls] = useState<TlsFilter>('all');
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<ServiceDomainItem | null>(null);
    const [validating, setValidating] = useState<Record<number, boolean>>({});
    const [validations, setValidations] = useState<Record<number, DomainValidation>>({});

    const validateDomain = async (d: ServiceDomainItem) => {
        setValidating((m) => ({ ...m, [d.id]: true }));
        try {
            const response = await fetch(`/services/${service.id}/domains/validate`, {
                method: 'POST',
                credentials: 'same-origin',
                headers: {
                    'Content-Type': 'application/json',
                    Accept: 'application/json',
                    'X-Requested-With': 'XMLHttpRequest',
                    'X-XSRF-TOKEN': csrfToken(),
                },
                body: JSON.stringify({ host: d.host, server_id: service.server_id }),
            });
            const result: DomainValidation = response.ok
                ? ((await response.json()) as DomainValidation)
                : {
                      valid: false,
                      resolved_ips: [],
                      expected_ip: null,
                      message: String(
                          (await response.json().catch(() => null))?.errors?.host?.[0] ??
                              'Could not validate the domain.',
                      ),
                  };
            setValidations((m) => ({ ...m, [d.id]: result }));
        } catch {
            toast.error('Could not validate the domain');
        } finally {
            setValidating((m) => ({ ...m, [d.id]: false }));
        }
    };

    const q = query.trim().toLowerCase();
    const visible = useMemo(
        () =>
            domains.filter((d) => {
                if (tls === 'https' && !d.https) return false;
                if (tls === 'http' && d.https) return false;
                if (!q) return true;
                return [d.host, d.path, d.service_name, d.port]
                    .filter((v) => v !== null && v !== undefined)
                    .join(' ')
                    .toLowerCase()
                    .includes(q);
            }),
        [domains, q, tls],
    );

    const pagination = usePagination(visible, 'service-domains');

    const openCreate = () => {
        setEditing(null);
        setSheetOpen(true);
    };

    const openEdit = (d: ServiceDomainItem) => {
        setEditing(d);
        setSheetOpen(true);
    };

    const createButton = (
        <Button type="button" onClick={openCreate} className="h-9 gap-1.5">
            <Plus className="size-3.5" /> Add Domain
        </Button>
    );

    return (
        <div className="flex min-h-0 w-full flex-1 flex-col gap-4">
            <SectionHeader
                title="Domains"
                description={`Routes, paths and TLS certificates for this ${service.kind === 'compose' ? 'compose stack' : 'application'}.`}
                action={
                    <>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            onClick={() => router.reload({ only: ['domains'] })}
                            aria-label="Refresh domains"
                            title="Refresh"
                            className="size-9 text-muted-foreground hover:text-foreground"
                        >
                            <RefreshCw className="size-4" />
                        </Button>
                        {createButton}
                    </>
                }
            />

            <Toolbar>
                <ToolbarSearch value={query} onChange={setQuery} placeholder="Search domains…" />

                <Select value={tls} onValueChange={(v) => v && setTls(v as TlsFilter)}>
                    <SelectTrigger className="h-9 w-auto rounded-lg bg-card">
                        <div className="flex min-w-0 items-center gap-2">
                            <ShieldCheck className="size-3.5 shrink-0 text-muted-foreground" />
                            <SelectValue>
                                {tls === 'all' ? 'All TLS' : tls === 'https' ? 'HTTPS only' : 'HTTP only'}
                            </SelectValue>
                        </div>
                    </SelectTrigger>
                    <SelectContent className="bg-card">
                        <SelectItem value="all">TLS: All</SelectItem>
                        <SelectItem value="https">TLS: HTTPS only</SelectItem>
                        <SelectItem value="http">TLS: HTTP only</SelectItem>
                    </SelectContent>
                </Select>

                <ViewToggle view={view} onChange={setView} />
            </Toolbar>

            <>
                {domains.length === 0 ? (
                    <ListEmpty
                        icon={Globe}
                        title="No domain routes yet"
                        description="Add a host to expose this service on your own domain."
                        action={createButton}
                    />
                ) : visible.length === 0 ? (
                    <ListEmpty
                        icon={Search}
                        title="No domains match your filters"
                        description="Try a different host, path or service — or clear the filters."
                        action={
                            <Button
                                type="button"
                                variant="ghost"
                                onClick={() => {
                                    setQuery('');
                                    setTls('all');
                                }}
                                className="gap-1.5 text-xs font-semibold"
                            >
                                <ArrowUpDown className="size-3.5" /> Clear filters
                            </Button>
                        }
                    />
                ) : view === 'grid' ? (
                    <div className="grid w-full grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-3 xl:grid-cols-4">
                        {visible.map((d) => (
                            <DomainCardItem
                                key={d.id}
                                domain={d}
                                onEdit={() => openEdit(d)}
                                onDelete={() => deleteDomain(d.id)}
                            />
                        ))}
                    </div>
                ) : (
                    <DataTable
                        storageKey="service-domains"
                        head={
                            <>
                                <Th first>Domain</Th>
                                <Th className="max-md:hidden">Path</Th>
                                <Th width={90} className="max-md:hidden">
                                    Port
                                </Th>
                                <Th>Routing</Th>
                                <Th align="right" width={130}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="domain" />}
                    >
                        {pagination.paged.map((d) => (
                            <Tr key={d.id} onClick={() => openEdit(d)}>
                                <Td first>
                                    <CellTitle
                                        icon={
                                            <CellIcon>
                                                <Globe className="size-4" />
                                            </CellIcon>
                                        }
                                        title={
                                            <a
                                                href={buildDomainUrl(d)}
                                                target="_blank"
                                                rel="noreferrer"
                                                onClick={(e) => e.stopPropagation()}
                                                className="font-mono text-xs hover:underline"
                                            >
                                                {d.host}
                                            </a>
                                        }
                                    />
                                </Td>
                                <Td mono muted className="max-md:hidden">
                                    {d.path || '/'}
                                </Td>
                                <Td mono muted className="max-md:hidden">
                                    {d.port || 80}
                                </Td>
                                <Td>
                                    <div className="flex flex-wrap items-center gap-1.5">
                                        <DomainChips domain={d} />
                                        {validations[d.id] && <ValidationBadge validation={validations[d.id]} />}
                                    </div>
                                </Td>
                                <Td align="right">
                                    <RowActions>
                                        <RowAction
                                            label={validating[d.id] ? 'Validating…' : 'Validate'}
                                            disabled={validating[d.id]}
                                            onClick={(e) => {
                                                e.stopPropagation();
                                                void validateDomain(d);
                                            }}
                                        >
                                            {validating[d.id] ? (
                                                <Loader2 className="size-3.5 animate-spin" />
                                            ) : (
                                                <ShieldCheck className="size-3.5" />
                                            )}
                                        </RowAction>
                                        <RowAction
                                            label="Open URL"
                                            onClick={() =>
                                                window.open(buildDomainUrl(d), '_blank', 'noopener,noreferrer')
                                            }
                                        >
                                            <ExternalLink className="size-3.5" />
                                        </RowAction>
                                        <RowAction label="Edit" onClick={() => openEdit(d)}>
                                            <Edit2 className="size-3.5" />
                                        </RowAction>
                                        <RowAction label="Delete" danger onClick={() => deleteDomain(d.id)}>
                                            <Trash2 className="size-3.5" />
                                        </RowAction>
                                    </RowActions>
                                </Td>
                            </Tr>
                        ))}
                    </DataTable>
                )}
            </>

            <DomainSheet
                service={service}
                servers={servers}
                domain={editing}
                open={sheetOpen}
                onOpenChange={setSheetOpen}
            />
        </div>
    );
}
