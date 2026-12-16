import { ServerRef, serverOption } from '../components/shared/ResourceIcons';
import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { useRetained } from '../hooks/useRetained';
import { toast } from '../lib/toast';
import { DataTable, TableFooter, Td, Th, Tr, usePagination } from '../components/ui/table';
import {
    CircleSlash,
    Clock3,
    FileKey,
    HardDrive,
    Loader2,
    MoreVertical,
    Pencil,
    Plus,
    RefreshCw,
    Search,
    Server,
    ShieldCheck,
    Trash2,
} from 'lucide-react';
import { type FormEvent, useEffect, useMemo, useState } from 'react';
import {
    ConfirmDialog,
    ListRegion,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    ViewGrid,
    ViewCard,
    CardHeader,
    CardBody,
    CardFooter,
    ViewToggle,
    useViewMode,
    FilterMenu,
    ClearFilters,
} from '../components/ListKit';
import { Advanced, Field, FieldRow, INPUT_CLS, SwitchRow, TEXTAREA_CLS } from '../components/shared/FormKit';
import { cn } from '../lib/utils';
import { Button } from '../components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../components/ui/dropdown';
import { SearchSelect } from '../components/ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { PaginationFooter, CellTitle, CellIcon, RowActions, Chip, StatusBadge } from '../components/ui/table';
import { allOption, dotOption, iconOption } from '../components/shared/OptionIcons';

interface CertificateItem {
    id: number;
    name: string;
    certificate_path: string;
    certificate_data: string;
    has_private_key: boolean;
    auto_renew: boolean;
    server_id: number | null;
    source: 'custom' | 'self_signed';
    domains: string | null;
    expires_at: string | null;
    install_status: 'pending' | 'installed' | 'failed' | null;
    install_error: string | null;
    installed_at: string | null;
    created_at: string;
    updated_at: string;
}

interface ServerOption {
    id: number;
    name: string;
    host: string;
    is_local: boolean | null;
    os_info?: string | null;
}

interface CertificateRenewal {
    id: number;
    certificate_id: number;
    status: string;
    error: string | null;
    started_at: string;
    finished_at: string | null;
}

const SOURCE_OPTIONS = [
    iconOption('custom', 'Upload PEM pair', FileKey),
    iconOption('self_signed', 'Generate self-signed', ShieldCheck),
];

function slugifyPath(value: string): string {
    return value
        .toLowerCase()
        .trim()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '');
}

function certificateChainCount(pem: string): number {
    return (pem.match(/-----BEGIN CERTIFICATE-----/g) || []).length;
}

function InstallState({ item }: { item: CertificateItem }) {
    const expiry = item.expires_at && new Date(item.expires_at).toLocaleDateString();
    return (
        <>
            {item.install_status === 'installed' && <StatusBadge tone="success">Installed</StatusBadge>}
            {item.install_status === 'pending' && <StatusBadge tone="warning">Installing…</StatusBadge>}
            {item.install_status === 'failed' && (
                <span title={item.install_error ?? undefined}>
                    <StatusBadge tone="danger">Install failed</StatusBadge>
                </span>
            )}
            {!item.install_status && <StatusBadge tone="neutral">Not installed</StatusBadge>}
            {expiry && <Chip>Expires {expiry}</Chip>}
        </>
    );
}

function InstallDot({ item }: { item: CertificateItem }) {
    const [dot, label] =
        item.install_status === 'installed'
            ? ['bg-emerald-500', 'Installed']
            : item.install_status === 'pending'
              ? ['bg-amber-500', 'Installing…']
              : item.install_status === 'failed'
                ? ['bg-red-500', 'Install failed']
                : ['bg-muted-foreground/40', 'Not installed'];
    return (
        <span className="flex shrink-0 items-center gap-1.5" title={item.install_error ?? undefined}>
            <span aria-hidden className={`size-1.5 rounded-full ${dot}`} />
            {label}
        </span>
    );
}

function serverLabel(serverId: number | null, servers: ServerOption[]): string {
    if (!serverId) return 'No server (stored only)';
    const server = servers.find((s) => s.id === serverId);
    if (!server) return 'Unknown server';
    return server.is_local ? server.name : `${server.name} (${server.host})`;
}

function CertificateServer({ item, servers }: { item: CertificateItem; servers: ServerOption[] }) {
    return (
        <ServerRef
            server={servers.find((s) => s.id === item.server_id)}
            fallback={serverLabel(item.server_id, servers)}
        >
            {serverLabel(item.server_id, servers)}
        </ServerRef>
    );
}

function CertificateMenu({
    item,
    onEdit,
    onHistory,
    onDelete,
}: {
    item: CertificateItem;
    onEdit: (item: CertificateItem) => void;
    onHistory: (item: CertificateItem) => void;
    onDelete: (item: CertificateItem) => void;
}) {
    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon"
                        aria-label="Certificate actions"
                        className="size-7 rounded-lg text-muted-foreground hover:text-foreground focus-visible:ring-0"
                    />
                }
            >
                <MoreVertical className="size-4" />
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="w-48">
                <DropdownMenuItem onClick={() => onEdit(item)} className="cursor-pointer gap-2 text-xs">
                    <Pencil className="size-3.5" /> Edit certificate
                </DropdownMenuItem>
                {item.server_id && (
                    <DropdownMenuItem
                        onClick={() =>
                            router.post(`/certificates/${item.id}/installations`, {}, { preserveScroll: true })
                        }
                        className="cursor-pointer gap-2 text-xs"
                    >
                        <HardDrive className="size-3.5" /> {item.installed_at ? 'Reinstall' : 'Install'} on server
                    </DropdownMenuItem>
                )}
                {item.source === 'self_signed' && (
                    <DropdownMenuItem
                        onClick={() =>
                            router.post(`/certificates/${item.id}/regenerations`, {}, { preserveScroll: true })
                        }
                        className="cursor-pointer gap-2 text-xs"
                    >
                        <RefreshCw className="size-3.5" /> Renew now
                    </DropdownMenuItem>
                )}
                <DropdownMenuItem onClick={() => onHistory(item)} className="cursor-pointer gap-2 text-xs">
                    <Clock3 className="size-3.5" /> Renewal history
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem
                    onClick={() => onDelete(item)}
                    variant="destructive"
                    className="cursor-pointer gap-2 text-xs"
                >
                    <Trash2 className="size-3.5" /> Delete certificate
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

export default function Certificates({
    certificates,
    servers,
}: {
    certificates: CertificateItem[];
    servers: ServerOption[];
}) {
    const [search, setSearch] = useState('');
    const [serverFilter, setServerFilter] = useState('all');
    const [renewFilter, setRenewFilter] = useState('all');
    const [view, setView] = useViewMode('certificates', 'grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<CertificateItem | null>(null);
    const [historyTarget, setHistoryTarget] = useState<CertificateItem | null>(null);
    const shownHistory = useRetained(historyTarget);
    const [deleteTarget, setDeleteTarget] = useState<CertificateItem | null>(null);

    const [renewals, setRenewals] = useState<CertificateRenewal[]>([]);
    const [renewCertData, setRenewCertData] = useState('');
    const [renewPrivateKey, setRenewPrivateKey] = useState('');

    const [renewalsPageToken, setRenewalsPageToken] = useState<string | null>(null);

    const renewalsHttp = useHttp<
        Record<string, never>,
        { results: CertificateRenewal[]; next_page_token: string | null }
    >({});
    const renewHttp = useHttp<{ certificate_data: string; private_key: string }, CertificateRenewal>({
        certificate_data: '',
        private_key: '',
    });

    const form = useForm<{
        name: string;
        certificate_path: string;
        certificate_data: string;
        private_key: string;
        auto_renew: boolean;
        server_id: number | null;
        source: 'custom' | 'self_signed';
        domains: string;
    }>({
        name: '',
        certificate_path: '',
        certificate_data: '',
        private_key: '',
        auto_renew: false,
        server_id: null,
        source: 'custom',
        domains: '',
    });
    const selfSigned = form.data.source === 'self_signed';

    // Installation runs in the queue, so the list is refreshed until it settles.
    const installing = certificates.some((item) => item.install_status === 'pending');
    useEffect(() => {
        if (!installing) return;
        const timer = window.setInterval(() => router.reload({ only: ['certificates'] }), 2000);
        return () => window.clearInterval(timer);
    }, [installing]);

    const hostId = servers.find((s) => s.is_local)?.id ?? null;

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return certificates.filter((item) => {
            if (serverFilter !== 'all' && String(item.server_id) !== serverFilter) return false;
            if (renewFilter !== 'all' && item.auto_renew !== (renewFilter === 'on')) return false;
            const server = servers.find((s) => s.id === item.server_id);
            return [item.name, item.certificate_path, server?.name, server?.host]
                .filter(Boolean)
                .join(' ')
                .toLowerCase()
                .includes(q);
        });
    }, [certificates, servers, search, serverFilter, renewFilter]);

    const pagination = usePagination(filtered, 'certificates');
    const renewalsPagination = usePagination(renewals, 'certificate-renewals');

    const openCreate = () => {
        setEditing(null);
        form.setData({
            name: '',
            certificate_path: '',
            certificate_data: '',
            private_key: '',
            auto_renew: false,
            server_id: hostId,
            source: 'custom',
            domains: '',
        });
        form.clearErrors();
        setSheetOpen(true);
    };

    const openEdit = (item: CertificateItem) => {
        setEditing(item);
        form.clearErrors();
        form.setData({
            name: item.name,
            certificate_path: item.certificate_path,
            certificate_data: item.certificate_data,
            private_key: '',
            auto_renew: item.auto_renew,
            server_id: item.server_id,
            source: item.source,
            domains: item.domains ?? '',
        });
        setSheetOpen(true);
    };

    const openHistory = (item: CertificateItem) => {
        setHistoryTarget(item);
        setRenewCertData('');
        setRenewPrivateKey('');
        setRenewals([]);
        setRenewalsPageToken(null);
        loadRenewals(item.id);
    };

    const loadRenewals = (certificateId: number, pageToken?: string) => {
        const query = new URLSearchParams({ max_page_size: '100' });
        if (pageToken) query.set('page_token', pageToken);
        void renewalsHttp.get(`/certificates/${certificateId}/renewals?${query}`, {
            onSuccess: (page) => {
                setRenewals((prev) => (pageToken ? [...prev, ...page.results] : page.results));
                setRenewalsPageToken(page.next_page_token);
            },
            onError: () => toast.error('Failed to load renewal history'),
        });
    };

    const submitForm = (e: FormEvent) => {
        e.preventDefault();
        if (editing) {
            form.patch(`/certificates/${editing.id}`, {
                onSuccess: () => {
                    setSheetOpen(false);
                    toast.success('Certificate updated');
                },
            });
        } else {
            form.post('/certificates', {
                onSuccess: () => {
                    setSheetOpen(false);
                    form.reset();
                    toast.success('Certificate saved');
                },
            });
        }
    };

    const submitRenew = (e: FormEvent) => {
        e.preventDefault();
        if (!historyTarget) return;
        renewHttp.transform(() => ({
            certificate_data: renewCertData,
            private_key: renewPrivateKey,
        }));
        void renewHttp.post(`/certificates/${historyTarget.id}/renewals`, {
            onSuccess: (created) => {
                setRenewals((prev) => [created, ...prev]);
                setRenewCertData('');
                setRenewPrivateKey('');
                toast.success('Certificate replaced successfully');
                router.reload({ only: ['certificates'] });
            },
            onError: (errors) => {
                toast.error(
                    errors.private_key ??
                        errors.certificate_data ??
                        'Failed to replace certificate. Check PEM chain and private key.',
                );
            },
        });
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        const target = deleteTarget;
        setDeleteTarget(null);
        router.delete(`/certificates/${target.id}`, {
            onSuccess: () => toast.success(`Certificate "${target.name}" deleted`),
        });
    };

    return (
        <div data-slot="page-inset" className="mx-auto flex h-full w-full max-w-[1920px] flex-col gap-5">
            <Head title="Certificates" />

            <SectionHeader
                title="Certificates"
                description="Install TLS certificates on a server's proxy. Private keys are stored encrypted."
                action={
                    <Button type="button" size="sm" onClick={openCreate} className="h-9 gap-1.5 px-3.5 text-xs">
                        <Plus className="size-3.5" />
                        New Certificate
                    </Button>
                }
            />

            <Toolbar action={<ViewToggle view={view} onChange={setView} />}>
                <ToolbarSearch
                    value={search}
                    onChange={setSearch}
                    placeholder="Search certificates, directories, or servers..."
                />
                <SearchSelect
                    searchable
                    variant="toolbar"
                    aria-label="Filter by server"
                    searchPlaceholder="Search servers…"
                    active={serverFilter !== 'all'}
                    value={serverFilter}
                    onValueChange={setServerFilter}
                    options={[allOption('all', 'All servers', Server), ...servers.map(serverOption)]}
                />
                <FilterMenu
                    title="Auto-renew"
                    value={renewFilter}
                    onChange={setRenewFilter}
                    options={[
                        allOption('all', 'Any renewal', RefreshCw),
                        dotOption('on', 'Auto-renew on', 'success'),
                        dotOption('off', 'Auto-renew off', 'muted'),
                    ]}
                />
                {(search || serverFilter !== 'all' || renewFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setServerFilter('all');
                            setRenewFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <div className="flex min-h-[320px] flex-col items-center justify-center gap-3 rounded-xl border border-dashed border-border bg-card/40 p-10 text-center">
                        <div className="flex size-10 items-center justify-center rounded-xl border border-border bg-background text-muted-foreground">
                            {certificates.length === 0 ? (
                                <ShieldCheck className="size-5" />
                            ) : (
                                <Search className="size-5" />
                            )}
                        </div>
                        <div className="space-y-1">
                            <p className="text-sm font-semibold text-foreground">
                                {certificates.length === 0 ? 'No certificates saved' : 'No matching certificates'}
                            </p>
                            <p className="max-w-sm text-xs text-muted-foreground">
                                {certificates.length === 0
                                    ? 'Upload a PEM pair or generate a self-signed certificate.'
                                    : 'Try adjusting your search or filters.'}
                            </p>
                        </div>
                        {certificates.length === 0 && (
                            <Button type="button" size="sm" onClick={openCreate} className="mt-1 gap-1.5 text-xs">
                                <Plus className="size-3.5" />
                                New Certificate
                            </Button>
                        )}
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((item) => {
                            const count = certificateChainCount(item.certificate_data);
                            return (
                                <ViewCard key={item.id}>
                                    <CardHeader
                                        icon={
                                            <div className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border bg-muted/40 text-primary">
                                                <ShieldCheck className="size-4" />
                                            </div>
                                        }
                                        title={item.name}
                                        subtitle={<span className="font-mono">{item.certificate_path}</span>}
                                    >
                                        <CertificateMenu
                                            item={item}
                                            onEdit={openEdit}
                                            onHistory={openHistory}
                                            onDelete={setDeleteTarget}
                                        />
                                    </CardHeader>

                                    <CardBody className="overflow-hidden">
                                        <span className="block truncate">
                                            {[
                                                item.source === 'self_signed'
                                                    ? 'Self-signed'
                                                    : count > 1
                                                      ? `${count} cert chain`
                                                      : 'PEM',
                                                item.expires_at
                                                    ? `Expires ${new Date(item.expires_at).toLocaleDateString()}`
                                                    : null,
                                                item.has_private_key ? null : 'No private key',
                                            ]
                                                .filter(Boolean)
                                                .join(' · ')}
                                        </span>
                                    </CardBody>

                                    <CardFooter at={item.updated_at ?? item.created_at}>
                                        <InstallDot item={item} />
                                        <span aria-hidden>·</span>
                                        <span className="truncate">
                                            {item.server_id
                                                ? (servers.find((s) => s.id === item.server_id)?.name ??
                                                  'Unknown server')
                                                : 'Stored only'}
                                        </span>
                                    </CardFooter>
                                </ViewCard>
                            );
                        })}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="certificates"
                        head={
                            <>
                                <Th first>Certificate</Th>
                                <Th className="max-md:hidden">Type</Th>
                                <Th width={160} className="max-lg:hidden">
                                    Server
                                </Th>
                                <Th width={140} className="max-lg:hidden">
                                    Private key
                                </Th>
                                <Th align="right" width={64}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="certificate" />}
                    >
                        {pagination.paged.map((item) => {
                            const count = certificateChainCount(item.certificate_data);
                            return (
                                <Tr key={item.id} onClick={() => openEdit(item)}>
                                    <Td first>
                                        <CellTitle
                                            icon={
                                                <CellIcon>
                                                    <ShieldCheck className="size-4" />
                                                </CellIcon>
                                            }
                                            title={item.name}
                                            subtitle={item.certificate_path}
                                            mono
                                        />
                                    </Td>
                                    <Td className="max-md:hidden">
                                        <Chip>
                                            {item.source === 'self_signed'
                                                ? 'Self-signed'
                                                : count > 1
                                                  ? `${count} cert chain`
                                                  : 'PEM'}
                                        </Chip>
                                        <InstallState item={item} />
                                        {item.auto_renew && <Chip>Auto-renew</Chip>}
                                    </Td>
                                    <Td muted className="max-lg:hidden">
                                        <CertificateServer item={item} servers={servers} />
                                    </Td>
                                    <Td muted className="max-lg:hidden">
                                        {item.has_private_key ? 'Encrypted key' : 'No key'}
                                    </Td>
                                    <Td align="right">
                                        <RowActions>
                                            <CertificateMenu
                                                item={item}
                                                onEdit={openEdit}
                                                onHistory={openHistory}
                                                onDelete={setDeleteTarget}
                                            />
                                        </RowActions>
                                    </Td>
                                </Tr>
                            );
                        })}
                    </DataTable>
                )}
            </ListRegion>

            <Sheet open={sheetOpen} onOpenChange={setSheetOpen}>
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>{editing ? 'Edit Certificate' : 'New Certificate'}</SheetTitle>
                        <SheetDescription>
                            {selfSigned
                                ? 'A key pair is generated for the domains you list.'
                                : 'Certificate chain and private key must be a matching PEM pair.'}
                        </SheetDescription>
                    </SheetHeader>

                    <form onSubmit={submitForm} className="flex min-h-0 flex-1 flex-col">
                        <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                            <Field label="Name" error={form.errors.name}>
                                <input
                                    value={form.data.name}
                                    onChange={(e) => {
                                        const val = e.target.value;
                                        form.setData((prev) => ({
                                            ...prev,
                                            name: val,
                                            certificate_path: editing ? prev.certificate_path : slugifyPath(val),
                                        }));
                                    }}
                                    placeholder="Production wildcard"
                                    className={INPUT_CLS}
                                />
                            </Field>

                            <FieldRow>
                                <Field label="Target server" error={form.errors.server_id}>
                                    <SearchSelect
                                        searchable
                                        aria-label="Target server"
                                        searchPlaceholder="Search servers…"
                                        placeholder="Select target server"
                                        value={form.data.server_id ? String(form.data.server_id) : 'none'}
                                        onValueChange={(val) =>
                                            form.setData('server_id', val !== 'none' ? Number(val) : null)
                                        }
                                        options={[
                                            iconOption('none', 'No server (stored only)', CircleSlash),
                                            ...servers.map((srv) => ({
                                                ...serverOption(srv),
                                                label: serverLabel(srv.id, servers),
                                                detail: undefined,
                                            })),
                                        ]}
                                    />
                                </Field>
                                {!editing && (
                                    <Field label="Source">
                                        <SearchSelect
                                            aria-label="Source"
                                            value={form.data.source}
                                            onValueChange={(val) =>
                                                form.setData('source', val === 'self_signed' ? 'self_signed' : 'custom')
                                            }
                                            options={SOURCE_OPTIONS}
                                        />
                                    </Field>
                                )}
                            </FieldRow>

                            {selfSigned ? (
                                <Field
                                    label="Domains"
                                    hint="Comma separated. *.example.com is allowed."
                                    error={form.errors.domains}
                                >
                                    <input
                                        aria-label="Domains"
                                        value={form.data.domains}
                                        onChange={(e) => form.setData('domains', e.target.value)}
                                        placeholder="app.example.com, *.example.com"
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                </Field>
                            ) : (
                                <>
                                    <Field label="Certificate chain" error={form.errors.certificate_data}>
                                        <textarea
                                            value={form.data.certificate_data}
                                            onChange={(e) => form.setData('certificate_data', e.target.value)}
                                            placeholder="-----BEGIN CERTIFICATE-----"
                                            rows={6}
                                            spellCheck={false}
                                            className={cn(TEXTAREA_CLS, 'resize-y font-mono text-xs')}
                                        />
                                    </Field>
                                    <Field
                                        label="Private key"
                                        error={form.errors.private_key}
                                        hint={
                                            editing
                                                ? 'Leave blank to keep the current encrypted private key.'
                                                : 'Stored encrypted at rest.'
                                        }
                                    >
                                        <textarea
                                            value={form.data.private_key}
                                            onChange={(e) => form.setData('private_key', e.target.value)}
                                            placeholder="-----BEGIN PRIVATE KEY-----"
                                            rows={5}
                                            spellCheck={false}
                                            className={cn(TEXTAREA_CLS, 'resize-y font-mono text-xs')}
                                        />
                                    </Field>
                                </>
                            )}

                            <SwitchRow
                                label="Auto-renew"
                                hint={
                                    selfSigned
                                        ? 'Regenerated and reinstalled 30 days before expiry.'
                                        : 'Uploaded pairs cannot be reissued. You are warned 30 days before expiry.'
                                }
                                checked={form.data.auto_renew}
                                onChange={(checked) => form.setData('auto_renew', checked)}
                            />

                            <Advanced
                                key={editing?.id ?? 'new'}
                                invalid={
                                    !!form.errors.certificate_path ||
                                    (!!form.data.name.trim() && !form.data.certificate_path.trim())
                                }
                            >
                                <Field
                                    label="Directory"
                                    hint="A unique identifier derived from the certificate name."
                                    error={form.errors.certificate_path}
                                >
                                    <input
                                        value={form.data.certificate_path}
                                        onChange={(e) => form.setData('certificate_path', slugifyPath(e.target.value))}
                                        placeholder="production-wildcard"
                                        disabled={Boolean(editing)}
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                </Field>
                            </Advanced>
                        </div>

                        <SheetFooter>
                            <Button
                                type="submit"
                                disabled={
                                    form.processing ||
                                    !form.data.name.trim() ||
                                    !form.data.certificate_path.trim() ||
                                    (selfSigned
                                        ? !form.data.domains.trim()
                                        : !form.data.certificate_data.trim() ||
                                          (!editing && !form.data.private_key.trim()))
                                }
                            >
                                {form.processing && <Loader2 className="mr-2 size-4 animate-spin" />}
                                {editing ? 'Save Changes' : 'Create'}
                            </Button>
                        </SheetFooter>
                    </form>
                </SheetContent>
            </Sheet>

            <Sheet open={Boolean(historyTarget)} onOpenChange={(open) => !open && setHistoryTarget(null)}>
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>Replace certificate &amp; history</SheetTitle>
                        <SheetDescription>
                            {shownHistory
                                ? `Save a renewed PEM pair for ${shownHistory.name} and review past replacements.`
                                : ''}
                        </SheetDescription>
                    </SheetHeader>

                    <div className="flex flex-1 flex-col gap-6 overflow-y-auto px-6 py-6">
                        <form onSubmit={submitRenew} className="flex flex-col gap-4">
                            <Field label="New certificate chain">
                                <textarea
                                    value={renewCertData}
                                    onChange={(e) => setRenewCertData(e.target.value)}
                                    placeholder="-----BEGIN CERTIFICATE-----"
                                    rows={5}
                                    spellCheck={false}
                                    className={cn(TEXTAREA_CLS, 'resize-y font-mono text-xs')}
                                />
                            </Field>
                            <Field label="New private key">
                                <textarea
                                    value={renewPrivateKey}
                                    onChange={(e) => setRenewPrivateKey(e.target.value)}
                                    placeholder="-----BEGIN PRIVATE KEY-----"
                                    rows={4}
                                    spellCheck={false}
                                    className={cn(TEXTAREA_CLS, 'resize-y font-mono text-xs')}
                                />
                            </Field>
                            <Button
                                type="submit"
                                disabled={renewHttp.processing || !renewCertData.trim() || !renewPrivateKey.trim()}
                            >
                                {renewHttp.processing ? (
                                    <Loader2 className="mr-2 size-4 animate-spin" />
                                ) : (
                                    <RefreshCw className="mr-2 size-4" />
                                )}
                                Replace certificate
                            </Button>
                        </form>

                        <Field label="Renewal history">
                            {renewalsHttp.processing && renewals.length === 0 ? (
                                <div className="flex items-center gap-2 py-6 text-xs text-muted-foreground">
                                    <Loader2 className="size-3.5 animate-spin" /> Loading history...
                                </div>
                            ) : renewals.length === 0 ? (
                                <p className="py-2 text-xs text-muted-foreground">No renewals recorded yet.</p>
                            ) : (
                                <DataTable
                                    storageKey="certificate-runs"
                                    className="min-h-[320px]"
                                    head={
                                        <>
                                            <Th first>Status</Th>
                                            <Th>Started</Th>
                                        </>
                                    }
                                    footer={
                                        <TableFooter
                                            page={renewalsPagination.page}
                                            pageSize={renewalsPagination.pageSize}
                                            total={renewalsPagination.total}
                                            totalPages={renewalsPagination.totalPages}
                                            onPageChange={renewalsPagination.setPage}
                                            onPageSizeChange={renewalsPagination.setPageSize}
                                            itemLabel={renewalsPagination.total === 1 ? 'renewal' : 'renewals'}
                                        />
                                    }
                                >
                                    {renewalsPagination.paged.map((r) => (
                                        <Tr key={r.id}>
                                            <Td first height={40}>
                                                <div>
                                                    <span
                                                        className={`font-semibold ${
                                                            r.status === 'succeeded'
                                                                ? 'text-emerald-700 dark:text-emerald-400'
                                                                : r.status === 'failed'
                                                                  ? 'text-destructive'
                                                                  : 'text-amber-700 dark:text-amber-400'
                                                        }`}
                                                    >
                                                        {r.status}
                                                    </span>
                                                    {r.error && (
                                                        <p className="mt-0.5 text-[11px] text-destructive">{r.error}</p>
                                                    )}
                                                </div>
                                            </Td>
                                            <Td mono muted>
                                                {new Date(r.started_at).toLocaleString()}
                                            </Td>
                                        </Tr>
                                    ))}
                                </DataTable>
                            )}
                            {shownHistory && renewalsPageToken && (
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    disabled={renewalsHttp.processing}
                                    onClick={() => loadRenewals(shownHistory.id, renewalsPageToken)}
                                >
                                    Load older renewals
                                </Button>
                            )}
                        </Field>
                    </div>
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={Boolean(deleteTarget)}
                onClose={() => setDeleteTarget(null)}
                onConfirm={confirmDelete}
                title="Delete certificate"
                description={
                    deleteTarget
                        ? `Are you sure you want to delete "${deleteTarget.name}"? This action cannot be undone.`
                        : ''
                }
            />
        </div>
    );
}
