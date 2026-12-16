import { RowMenu } from '../components/ListKit';
import { Head, router, useForm } from '@inertiajs/react';
import { Cloud, Globe, Layers, Loader2, Lock, Plus, RefreshCw, Trash2 } from 'lucide-react';
import { type FormEvent, useEffect, useState } from 'react';
import {
    ConfirmDialog,
    ListRegion,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    FilterMenu,
    ClearFilters,
    ToolbarButton,
} from '../components/ListKit';
import { INPUT_CLS, TEXTAREA_CLS } from '../components/services/types';
import { CopyValue, type DnsProvider, type DnsZone } from '../components/shared/dns';
import {
    CONTENT_HINTS,
    formatTtl,
    isProxiable,
    joinParts,
    normalizeContent,
    PARTS,
    PLACEHOLDERS,
    RECORD_TYPES,
    recordIssues,
    recordTypesFor,
    splitParts,
    TTL_RULES,
} from '../components/shared/dnsRecords';
import { FormErrors } from '../components/shared/FormErrors';
import { Advanced, Field, FieldRow } from '../components/shared/FormKit';
import { Button } from '../components/ui/button';
import { Checkbox } from '../components/ui/checkbox';
import { SearchSelect } from '../components/ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { Switch } from '../components/ui/switch';
import { Chip, DataTable, PaginationFooter, TableEmpty, Td, Th, Tr, usePagination } from '../components/ui/table';
import { setPageContext } from '../lib/pageContextNav';
import { cn } from '../lib/utils';
import { allOption, iconOption } from '../components/shared/OptionIcons';

interface DnsRecord {
    id: number;
    name: string;
    record_type: string;
    content: string;
    ttl: number;
    proxied: boolean;
    /// Why the record is read-only here, such as a Route 53 alias.
    note: string | null;
}

const FIELD_CLS = cn(INPUT_CLS, 'font-mono aria-invalid:border-destructive');

/** Grid columns for values edited in parts; an SRV target takes its own row. */
const PART_COLUMNS: Record<string, string> = {
    MX: 'grid-cols-[6rem_1fr]',
    SRV: 'grid-cols-3',
    CAA: 'grid-cols-[4.5rem_8rem_1fr]',
};

type Sort = 'name' | 'type' | 'content' | 'proxied' | 'ttl';

const COMPARE: Record<Sort, (a: DnsRecord, b: DnsRecord) => number> = {
    name: (a, b) => a.name.localeCompare(b.name),
    type: (a, b) => a.record_type.localeCompare(b.record_type),
    content: (a, b) => a.content.localeCompare(b.content),
    proxied: (a, b) => Number(a.proxied) - Number(b.proxied),
    ttl: (a, b) => a.ttl - b.ttl,
};

export default function DnsRecords({
    provider,
    zone,
    records,
    sync_error: syncError,
}: {
    provider: DnsProvider;
    zone: DnsZone;
    records: DnsRecord[];
    sync_error: string | null;
}) {
    const [sort, setSort] = useState<{ by: Sort; desc: boolean }>({
        by: 'name',
        desc: false,
    });
    const [selected, setSelected] = useState<number[]>([]);
    const [bulkDelete, setBulkDelete] = useState(false);
    const [actionErrors, setActionErrors] = useState<Record<string, string>>({});
    const [search, setSearch] = useState('');
    const [typeFilter, setTypeFilter] = useState('all');
    const [proxyFilter, setProxyFilter] = useState('all');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<DnsRecord | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<DnsRecord | null>(null);
    const [syncing, setSyncing] = useState(false);
    const form = useForm({
        record_type: 'A',
        name: '',
        content: '',
        ttl: '',
        proxied: false,
    });

    const { name: _name, content: _content, ttl: _ttl, ...otherErrors } = form.errors;
    const query = search.trim().toLowerCase();
    const filtered = records.filter(
        (r) =>
            (typeFilter === 'all' || r.record_type === typeFilter) &&
            (proxyFilter === 'all' || r.proxied === (proxyFilter === 'proxied')) &&
            `${r.record_type} ${r.name} ${r.content}`.toLowerCase().includes(query),
    );
    filtered.sort((a, b) => COMPARE[sort.by](a, b) * (sort.desc ? -1 : 1));
    const pagination = usePagination(filtered, 'dns-records');
    const sortable = (by: Sort) => ({
        sorted: sort.by === by ? (sort.desc ? ('desc' as const) : ('asc' as const)) : undefined,
        onSort: () => {
            setSort({ by, desc: sort.by === by && !sort.desc });
            pagination.setPage(1);
        },
    });
    const cloudflare = provider.provider_type === 'CLOUDFLARE';
    const type = form.data.record_type;
    const proxiable = isProxiable(provider.provider_type, type);
    const autoTtl = proxiable && form.data.proxied;
    const ttlRule = TTL_RULES[provider.provider_type];
    const parts = splitParts(type, form.data.content);
    const typedName = form.data.name.trim().replace(/\.$/, '').toLowerCase();
    const apex = zone.name.toLowerCase();
    const atApex = typedName === '@' || typedName === apex;
    // Mirrors how the handler expands a typed name.
    const fullName = atApex
        ? zone.name
        : typedName.endsWith(`.${apex}`)
          ? typedName
          : typedName && `${typedName}.${apex}`;
    const typeDetail = RECORD_TYPES.find((option) => option.value === type)?.detail;
    const rootCname = type === 'CNAME' && !cloudflare && atApex;
    const multiline = ['TXT', 'NS'].includes(type) || form.data.content.includes('\n');
    // Route 53 sets take one value per line.
    const useTextarea = multiline || provider.provider_type === 'ROUTE53';
    const isEditable = (record: DnsRecord) =>
        !record.note && recordTypesFor(provider.provider_type).some((option) => option.value === record.record_type);
    const selectable = pagination.paged.filter(isEditable).map((r) => r.id);
    const allSelected = selectable.length > 0 && selectable.every((id) => selected.includes(id));
    // Ids that a sync removed are not counted.
    const chosen = records.filter((r) => selected.includes(r.id)).map((r) => r.id);
    const proxiedCount = records.filter((r) => r.proxied).length;

    const toggleProxy = (record: DnsRecord) =>
        router.patch(
            `/dns-records/${record.id}`,
            {
                record_type: record.record_type,
                name: record.name,
                content: record.content,
                ttl: record.ttl,
                proxied: !record.proxied,
            },
            {
                preserveScroll: true,
                preserveState: true,
                onSuccess: () => setActionErrors({}),
                onError: setActionErrors,
            },
        );

    const deleteChosen = () =>
        router.delete(`/dns-zones/${zone.id}/records`, {
            data: { ids: chosen },
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => setSelected([]),
            onError: setActionErrors,
            onFinish: () => setBulkDelete(false),
        });

    useEffect(() => {
        setPageContext({
            breadcrumbs: [
                { label: 'DNS Providers', href: '/dns-providers' },
                { label: provider.name, href: `/dns-providers/${provider.id}` },
                { label: zone.name },
            ],
        });
        return () => setPageContext(null);
    }, [provider.id, provider.name, zone.name]);

    const open = (record: DnsRecord | null) => {
        setEditing(record);
        form.clearErrors();
        form.setData({
            record_type: record?.record_type ?? 'A',
            name: record?.name ?? '',
            content: record?.content ?? '',
            // Cloudflare's 1 means Auto; elsewhere it is a real TTL.
            ttl: record && record.ttl > (cloudflare ? 1 : 0) ? String(record.ttl) : '',
            proxied: record?.proxied ?? false,
        });
        setSheetOpen(true);
    };

    const submit = (event: FormEvent) => {
        event.preventDefault();
        const issues = recordIssues(provider.provider_type, form.data, autoTtl);
        if (Object.keys(issues).length > 0) {
            form.setError(issues);
            return;
        }
        form.clearErrors();
        form.transform((data) => ({
            ...data,
            content: normalizeContent(data.record_type, data.content),
            ttl: data.ttl && !autoTtl ? Number(data.ttl) : null,
            proxied: proxiable && data.proxied,
        }));
        const options = {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => setSheetOpen(false),
        };
        if (editing) form.patch(`/dns-records/${editing.id}`, options);
        else form.post(`/dns-zones/${zone.id}/records`, options);
    };

    const sync = () =>
        router.post(
            `/dns-zones/${zone.id}/sync`,
            {},
            {
                preserveScroll: true,
                onStart: () => setSyncing(true),
                onFinish: () => setSyncing(false),
            },
        );

    return (
        <>
            <Head title={zone.name} />
            <SectionHeader
                title={zone.name}
                description={`Changes are applied at the provider immediately. ${records.length} records${
                    cloudflare ? `, ${proxiedCount} proxied, ${records.length - proxiedCount} DNS only` : ''
                }.`}
                action={
                    <>
                        <Button variant="outline" onClick={sync} disabled={syncing} className="h-9 gap-1.5">
                            <RefreshCw className={`size-3.5 ${syncing ? 'animate-spin' : ''}`} />
                            Sync
                        </Button>
                        <Button onClick={() => open(null)} className="h-9 gap-1.5">
                            <Plus className="size-3.5" />
                            New Record
                        </Button>
                    </>
                }
            />

            {syncError && <FormErrors errors={{ sync: `Record sync failed. ${syncError}` }} />}
            <FormErrors errors={actionErrors} />

            <Toolbar>
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search Records" />
                <FilterMenu
                    searchable={false}
                    title="Record type"
                    value={typeFilter}
                    onChange={setTypeFilter}
                    options={[{ value: 'all', label: 'All types' }, ...RECORD_TYPES]}
                />
                {cloudflare && (
                    <FilterMenu
                        title="Proxy"
                        value={proxyFilter}
                        onChange={setProxyFilter}
                        options={[
                            allOption('all', 'Any proxy mode', Layers),
                            iconOption('proxied', 'Proxied', Cloud),
                            iconOption('direct', 'DNS only', Globe),
                        ]}
                    />
                )}
                {chosen.length > 0 && (
                    <ToolbarButton
                        icon={Trash2}
                        label={chosen.length}
                        tone="destructive"
                        title={`Delete ${chosen.length} selected`}
                        aria-label={`Delete ${chosen.length} selected`}
                        onClick={() => setBulkDelete(true)}
                    />
                )}
                {(search || typeFilter !== 'all' || proxyFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setTypeFilter('all');
                            setProxyFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <TableEmpty
                        title={records.length === 0 ? 'No records yet' : 'No matching records'}
                        hint={records.length === 0 ? 'Sync to load this zone, or add a record.' : undefined}
                    />
                ) : (
                    <DataTable
                        storageKey="dns-records"
                        head={
                            <>
                                <Th first width={56} minWidth={56}>
                                    <Checkbox
                                        checked={allSelected}
                                        disabled={selectable.length === 0}
                                        onCheckedChange={(checked) => setSelected(checked ? selectable : [])}
                                    />
                                </Th>
                                <Th width={100} {...sortable('type')}>
                                    Type
                                </Th>
                                <Th width={260} {...sortable('name')}>
                                    Name
                                </Th>
                                <Th {...sortable('content')}>Content</Th>
                                <Th width={90} className="max-md:hidden" {...sortable('ttl')}>
                                    TTL
                                </Th>
                                {cloudflare && (
                                    <Th width={120} className="max-md:hidden" {...sortable('proxied')}>
                                        Proxy
                                    </Th>
                                )}
                                <Th align="right" width={64}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="record" />}
                    >
                        {pagination.paged.map((record) => {
                            const editable = isEditable(record);
                            return (
                                <Tr key={record.id} onClick={editable ? () => open(record) : undefined}>
                                    <Td first>
                                        <Checkbox
                                            checked={selected.includes(record.id)}
                                            disabled={!editable}
                                            onCheckedChange={(checked) =>
                                                setSelected(
                                                    checked
                                                        ? [...selected, record.id]
                                                        : selected.filter((id) => id !== record.id),
                                                )
                                            }
                                        />
                                    </Td>
                                    <Td>
                                        <Chip>{record.record_type}</Chip>
                                    </Td>
                                    <Td mono>{record.name}</Td>
                                    <Td mono muted>
                                        <span className="flex min-w-0 items-center gap-1.5">
                                            <span className="truncate">{record.content}</span>
                                            <CopyValue value={record.content} />
                                            {record.note && <Chip>{record.note}</Chip>}
                                        </span>
                                    </Td>
                                    <Td muted className="max-md:hidden">
                                        {record.proxied
                                            ? 'Auto'
                                            : record.note && !record.ttl
                                              ? '—'
                                              : formatTtl(record.ttl)}
                                    </Td>
                                    {cloudflare && (
                                        <Td muted className="max-md:hidden">
                                            {isProxiable(provider.provider_type, record.record_type) ? (
                                                <button
                                                    type="button"
                                                    title={record.proxied ? 'Switch to DNS only' : 'Enable proxy'}
                                                    onClick={(event) => {
                                                        event.stopPropagation();
                                                        toggleProxy(record);
                                                    }}
                                                    className="flex cursor-pointer items-center gap-1.5 hover:text-foreground"
                                                >
                                                    <span
                                                        className={`size-1.5 rounded-full ${record.proxied ? 'bg-orange-500' : 'bg-muted-foreground/50'}`}
                                                    />
                                                    {record.proxied ? 'Proxied' : 'DNS only'}
                                                </button>
                                            ) : (
                                                'DNS only'
                                            )}
                                        </Td>
                                    )}
                                    <Td align="right">
                                        {editable ? (
                                            <RowMenu
                                                label="Record"
                                                onEdit={() => open(record)}
                                                onDelete={() => setDeleteTarget(record)}
                                            />
                                        ) : (
                                            <Chip>Read-only</Chip>
                                        )}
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
                        <SheetTitle>{editing ? `Edit ${type} Record` : 'New Record'}</SheetTitle>
                        <SheetDescription>
                            {editing && typeDetail ? `${typeDetail} · ${zone.name}` : zone.name}
                        </SheetDescription>
                    </SheetHeader>

                    <form noValidate onSubmit={submit} autoComplete="off" className="flex min-h-0 flex-1 flex-col">
                        <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                            <FieldRow>
                                {!editing && (
                                    <Field label="Type" hint={typeDetail}>
                                        <SearchSelect
                                            aria-label="Record type"
                                            options={recordTypesFor(provider.provider_type)}
                                            value={type}
                                            onValueChange={(value) =>
                                                form.setData({
                                                    ...form.data,
                                                    record_type: value,
                                                    content: '',
                                                    proxied: false,
                                                })
                                            }
                                        />
                                    </Field>
                                )}

                                <Field
                                    label="Name"
                                    error={form.errors.name}
                                    hint={
                                        rootCname ? (
                                            'Most providers reject a CNAME at the zone root. Use A/AAAA or a subdomain.'
                                        ) : fullName ? (
                                            <>
                                                Resolves to{' '}
                                                <span className="font-mono break-all text-foreground">{fullName}</span>
                                            </>
                                        ) : (
                                            `Use @ for ${zone.name} itself.`
                                        )
                                    }
                                >
                                    <input
                                        id="record-name"
                                        value={form.data.name}
                                        onChange={(e) => form.setData('name', e.target.value)}
                                        placeholder="www"
                                        aria-invalid={!!form.errors.name}
                                        className={FIELD_CLS}
                                    />
                                </Field>
                            </FieldRow>

                            {parts ? (
                                <Field label="Value" error={form.errors.content}>
                                    <div className={cn('grid gap-2.5', PART_COLUMNS[type])}>
                                        {PARTS[type].map((part, index) => (
                                            <label
                                                key={part.label}
                                                className={cn(
                                                    'flex min-w-0 flex-col gap-1 text-[11px] font-medium text-muted-foreground',
                                                    part.label === 'Target' && 'col-span-full',
                                                )}
                                            >
                                                {part.label}
                                                <input
                                                    type={part.numeric ? 'number' : 'text'}
                                                    min={part.numeric ? 0 : undefined}
                                                    value={parts[index]}
                                                    onChange={(e) => {
                                                        // Spaces separate the parts; only a CAA value may hold them.
                                                        const typed =
                                                            part.label === 'Value'
                                                                ? e.target.value
                                                                : e.target.value.replace(/\s/g, '');
                                                        form.setData(
                                                            'content',
                                                            joinParts(
                                                                type,
                                                                parts.map((old, i) => (i === index ? typed : old)),
                                                            ),
                                                        );
                                                    }}
                                                    placeholder={part.placeholder}
                                                    aria-invalid={!!form.errors.content && !parts[index].trim()}
                                                    className={FIELD_CLS}
                                                />
                                            </label>
                                        ))}
                                    </div>
                                </Field>
                            ) : (
                                <Field
                                    label="Value"
                                    error={form.errors.content}
                                    hint={
                                        PARTS[type]
                                            ? `Not in the usual ${type} format, so it is edited as raw text.`
                                            : provider.provider_type === 'ROUTE53'
                                              ? 'One value per line.'
                                              : CONTENT_HINTS[type]
                                    }
                                >
                                    {useTextarea ? (
                                        <textarea
                                            id="record-content"
                                            value={form.data.content}
                                            onChange={(e) => form.setData('content', e.target.value)}
                                            placeholder={PLACEHOLDERS[type]}
                                            rows={4}
                                            aria-invalid={!!form.errors.content}
                                            className={cn(
                                                TEXTAREA_CLS,
                                                'resize-y font-mono leading-relaxed break-all aria-invalid:border-destructive',
                                            )}
                                        />
                                    ) : (
                                        <input
                                            id="record-content"
                                            value={form.data.content}
                                            onChange={(e) => form.setData('content', e.target.value)}
                                            placeholder={PLACEHOLDERS[type]}
                                            aria-invalid={!!form.errors.content}
                                            className={FIELD_CLS}
                                        />
                                    )}
                                </Field>
                            )}

                            {proxiable && (
                                <label className="flex cursor-pointer items-center gap-3 rounded-lg border px-3 py-2.5 transition-colors hover:bg-foreground/[0.02]">
                                    <Cloud
                                        className={cn(
                                            'size-5 shrink-0',
                                            form.data.proxied
                                                ? 'fill-orange-500/20 text-orange-500'
                                                : 'text-muted-foreground',
                                        )}
                                        aria-hidden
                                    />
                                    <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                                        <span className="text-xs font-medium text-foreground">
                                            Proxy through Cloudflare
                                        </span>
                                        <span className="text-[11px] leading-snug text-muted-foreground">
                                            {form.data.proxied
                                                ? 'Proxied: traffic passes through Cloudflare, hiding the target IP.'
                                                : 'DNS only: clients connect straight to the target.'}
                                        </span>
                                    </span>
                                    <Switch
                                        aria-label="Proxy through Cloudflare"
                                        checked={form.data.proxied}
                                        onCheckedChange={(proxied) => form.setData('proxied', proxied)}
                                    />
                                </label>
                            )}

                            <Advanced
                                defaultOpen={!!editing && (!!form.data.ttl || autoTtl)}
                                invalid={!autoTtl && !!form.errors.ttl}
                            >
                                <Field
                                    label="TTL"
                                    optional
                                    error={autoTtl ? undefined : form.errors.ttl}
                                    hint={autoTtl ? 'Proxied records always use Auto.' : ttlRule.hint}
                                >
                                    <div className="relative">
                                        <input
                                            id="record-ttl"
                                            type="number"
                                            disabled={autoTtl}
                                            value={autoTtl ? '' : form.data.ttl}
                                            onChange={(e) => form.setData('ttl', e.target.value)}
                                            placeholder={autoTtl ? 'Auto' : 'Provider default'}
                                            aria-invalid={!autoTtl && !!form.errors.ttl}
                                            className={cn(FIELD_CLS, 'pr-20 disabled:border-dashed disabled:bg-muted')}
                                        />
                                        <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center gap-1.5 text-xs text-muted-foreground">
                                            {autoTtl ? <Lock className="size-3.5" aria-hidden /> : 'seconds'}
                                        </span>
                                    </div>
                                </Field>
                            </Advanced>
                        </div>
                        <FormErrors errors={otherErrors} />

                        <SheetFooter>
                            <Button type="submit" disabled={form.processing}>
                                {form.processing && <Loader2 className="mr-2 size-4 animate-spin" />}
                                {editing ? 'Save Changes' : 'Create'}
                            </Button>
                        </SheetFooter>
                    </form>
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                title="Delete Record"
                description={`Delete the ${deleteTarget?.record_type ?? ''} record "${deleteTarget?.name ?? ''}" at the provider? This cannot be undone.`}
                confirmLabel="Delete"
                onConfirm={() =>
                    deleteTarget &&
                    router.delete(`/dns-records/${deleteTarget.id}`, {
                        preserveScroll: true,
                        onSuccess: () => setActionErrors({}),
                        onError: setActionErrors,
                        onFinish: () => setDeleteTarget(null),
                    })
                }
            />

            <ConfirmDialog
                open={bulkDelete}
                onClose={() => setBulkDelete(false)}
                title="Delete Records"
                description={`Delete ${chosen.length} records at the provider? This cannot be undone.`}
                confirmLabel="Delete"
                onConfirm={deleteChosen}
            />
        </>
    );
}
