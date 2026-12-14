import { RowMenu } from '../ListKit';
import { router } from '@inertiajs/react';
import {
    ArrowUpDown,
    Check,
    Copy,
    Edit2,
    ExternalLink,
    Globe,
    Loader2,
    Lock as LockIcon,
    LockOpen,
    MoreVertical,
    Plus,
    RefreshCw,
    Search,
    ShieldCheck,
    Trash2,
} from 'lucide-react';
import { type ReactNode, useMemo, useState } from 'react';
import { toast } from '../../lib/toast';
import {
    CardBody,
    CardFooter,
    CardHeader,
    FilterMenu,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    ViewCard,
    ViewToggle,
    useViewMode,
} from '../ListKit';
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
import { type ServerItem, type ServiceDetail, type ServiceDomainItem } from './types';
import { copyText } from '../../lib/clipboard';
import { DataTable, PaginationFooter, Th, Tr, Td, usePagination, CellTitle, CellIcon } from '../ui/table';

type TlsFilter = 'all' | 'https' | 'http';

function buildDomainUrl(d: ServiceDomainItem): string {
    const path = d.path && d.path !== '/' ? d.path : '';
    return `${d.https ? 'https' : 'http'}://${d.host}${path}`;
}

function certLabel({ certificate_type, custom_cert_resolver }: ServiceDomainItem): string {
    const c = (certificate_type || 'none').toUpperCase();
    if (c === 'LETSENCRYPT') return "Let's Encrypt";
    if (c === 'CUSTOM') return custom_cert_resolver ? `Resolver: ${custom_cert_resolver}` : 'Custom resolver';
    return 'Manual/default TLS';
}

function pathLabel(d: ServiceDomainItem): string {
    const path = d.path || '/';
    return d.internal_path ? `${path} → ${d.internal_path}` : path;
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
            {domain.https && <Chip>{certLabel(domain)}</Chip>}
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
    validation,
    validating,
    onValidate,
    onEdit,
    onDelete,
}: {
    domain: ServiceDomainItem;
    validation?: DomainValidation;
    validating: boolean;
    onValidate: () => void;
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
            <CardHeader
                icon={
                    <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05]">
                        <Globe className="size-4 text-muted-foreground" />
                    </div>
                }
                title={
                    <a
                        href={url}
                        target="_blank"
                        rel="noreferrer"
                        className="flex min-w-0 items-center gap-1 font-mono hover:underline"
                    >
                        <span className="truncate">{domain.host}</span>
                        <ExternalLink className="size-3 shrink-0 text-muted-foreground" />
                    </a>
                }
                subtitle={<span className="font-mono">{pathLabel(domain)}</span>}
            >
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
                        <MoreVertical className="size-4" />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-44">
                        <DropdownMenuItem className="cursor-pointer gap-2" onClick={onEdit}>
                            <Edit2 className="size-3.5" /> Edit route
                        </DropdownMenuItem>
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
                        <DropdownMenuItem className="cursor-pointer gap-2" disabled={validating} onClick={onValidate}>
                            {validating ? (
                                <Loader2 className="size-3.5 animate-spin" />
                            ) : (
                                <ShieldCheck className="size-3.5" />
                            )}
                            {validating ? 'Validating…' : 'Validate DNS'}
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
            </CardHeader>

            <CardBody className="flex flex-wrap items-center gap-1.5">
                <span>{domain.https ? certLabel(domain) : 'No TLS certificate'}</span>
                {validation && <ValidationBadge validation={validation} />}
            </CardBody>

            <CardFooter at={domain.updated_at ?? domain.created_at}>
                <span className="flex shrink-0 items-center gap-1.5">
                    <span
                        aria-hidden
                        className={cn(
                            'size-1.5 rounded-full',
                            domain.https ? 'bg-emerald-500' : 'bg-muted-foreground/40',
                        )}
                    />
                    <span className="font-medium text-foreground">{domain.https ? 'HTTPS' : 'HTTP'}</span>
                </span>
                <span aria-hidden className="text-muted-foreground/40">
                    ·
                </span>
                <span title={domain.service_name ?? undefined} className="min-w-0 truncate">
                    {domain.service_name ?? 'No service'}
                </span>
                <span className="shrink-0 font-mono">:{domain.port || 80}</span>
            </CardFooter>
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
    const [view, setView] = useViewMode('domainstab', 'grid');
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
            const detail = result.resolved_ips.length
                ? ` Resolved: ${result.resolved_ips.join(', ')}${result.expected_ip ? ` · Expected: ${result.expected_ip}` : ''}`
                : '';
            if (result.valid) toast.success(`${d.host}: DNS is valid.${detail}`);
            else toast.error(`${result.message}${detail}`);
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
            <Plus className="size-3.5" /> New Domain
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

                <FilterMenu
                    title="TLS"
                    value={tls}
                    onChange={setTls}
                    options={[
                        {
                            value: 'all',
                            label: 'TLS: All',
                            icon: <ShieldCheck className="size-4 text-muted-foreground" />,
                        },
                        {
                            value: 'https',
                            label: 'TLS: HTTPS only',
                            icon: <LockIcon className="size-4 text-emerald-600" />,
                        },
                        {
                            value: 'http',
                            label: 'TLS: HTTP only',
                            icon: <LockOpen className="size-4 text-muted-foreground" />,
                        },
                    ]}
                />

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
                    <div className="grid w-full grid-cols-[repeat(auto-fill,minmax(min(100%,23rem),1fr))] gap-3">
                        {visible.map((d) => (
                            <DomainCardItem
                                key={d.id}
                                domain={d}
                                validation={validations[d.id]}
                                validating={!!validating[d.id]}
                                onValidate={() => void validateDomain(d)}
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
                                <Th align="right" width={64}>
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
                                    {pathLabel(d)}
                                </Td>
                                <Td mono muted className="max-md:hidden">
                                    {d.port || 80}
                                </Td>
                                <Td>
                                    <div className="flex items-center gap-1.5 overflow-hidden">
                                        <DomainChips domain={d} />
                                        {validations[d.id] && <ValidationBadge validation={validations[d.id]} />}
                                    </div>
                                </Td>
                                <Td align="right">
                                    <RowMenu
                                        label={d.host}
                                        onEdit={() => openEdit(d)}
                                        onDelete={() => deleteDomain(d.id)}
                                    >
                                        <DropdownMenuItem
                                            disabled={validating[d.id]}
                                            onClick={() => void validateDomain(d)}
                                            className="gap-2 text-xs"
                                        >
                                            {validating[d.id] ? (
                                                <Loader2 className="size-3.5 animate-spin" />
                                            ) : (
                                                <ShieldCheck className="size-3.5" />
                                            )}
                                            {validating[d.id] ? 'Validating…' : 'Validate DNS'}
                                        </DropdownMenuItem>
                                        <DropdownMenuItem
                                            onClick={() =>
                                                window.open(buildDomainUrl(d), '_blank', 'noopener,noreferrer')
                                            }
                                            className="gap-2 text-xs"
                                        >
                                            <ExternalLink className="size-3.5" /> Open URL
                                        </DropdownMenuItem>
                                    </RowMenu>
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
