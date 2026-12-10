import { Head, router, useForm } from '@inertiajs/react';
import { Loader2, Pencil, Plus, RefreshCw, Trash2 } from 'lucide-react';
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
    ToolbarMenu,
} from '../components/ListKit';
import { CopyValue, type DnsProvider, type DnsZone, inputClass } from '../components/shared/dns';
import {
    formatTtl,
    isEditable,
    isProxiable,
    joinParts,
    PARTS,
    PLACEHOLDERS,
    RECORD_TYPES,
    recordIssues,
    recordTypesFor,
    splitParts,
    TTL_RULES,
} from '../components/shared/dnsRecords';
import { FormErrors } from '../components/shared/FormErrors';
import { WizardField } from '../components/shared/StepTimeline';
import { Button } from '../components/ui/button';
import { Checkbox } from '../components/ui/checkbox';
import { SearchSelect } from '../components/ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import {
    Chip,
    DataTable,
    PaginationFooter,
    RowAction,
    RowActions,
    TableEmpty,
    Td,
    Th,
    Tr,
    usePagination,
} from '../components/ui/table';
import { setPageContext } from '../lib/pageContextNav';

interface DnsRecord {
    id: number;
    name: string;
    record_type: string;
    content: string;
    ttl: number;
    proxied: boolean;
}

type Sort = 'name' | 'type' | 'ttl';

const SORTS: { value: Sort; label: string }[] = [
    { value: 'name', label: 'Name' },
    { value: 'type', label: 'Type' },
    { value: 'ttl', label: 'TTL' },
];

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
    const [sort, setSort] = useState<Sort>('name');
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
    const form = useForm({ record_type: 'A', name: '', content: '', ttl: '', proxied: false });

    const { content: _content, ttl: _ttl, ...otherErrors } = form.errors;
    const query = search.trim().toLowerCase();
    const filtered = records.filter(
        (r) =>
            (typeFilter === 'all' || r.record_type === typeFilter) &&
            (proxyFilter === 'all' || r.proxied === (proxyFilter === 'proxied')) &&
            `${r.record_type} ${r.name} ${r.content}`.toLowerCase().includes(query),
    );
    filtered.sort((a, b) => {
        if (sort === 'ttl') return a.ttl - b.ttl;
        if (sort === 'type') return a.record_type.localeCompare(b.record_type);
        return a.name.localeCompare(b.name);
    });
    const pagination = usePagination(filtered, 'dns-records');
    const cloudflare = provider.provider_type === 'CLOUDFLARE';
    const type = form.data.record_type;
    const proxiable = isProxiable(provider.provider_type, type);
    const autoTtl = proxiable && form.data.proxied;
    const ttlRule = TTL_RULES[provider.provider_type];
    const parts = splitParts(type, form.data.content);
    const rootCname = type === 'CNAME' && !cloudflare && ['', '@', zone.name].includes(form.data.name.trim());
    const selectable = pagination.paged.filter((r) => isEditable(r.record_type)).map((r) => r.id);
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
            ttl: record && record.ttl > 1 ? String(record.ttl) : '',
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
            ttl: data.ttl && !autoTtl ? Number(data.ttl) : null,
            proxied: proxiable && data.proxied,
        }));
        const options = { preserveScroll: true, preserveState: true, onSuccess: () => setSheetOpen(false) };
        if (editing) form.patch(`/dns-records/${editing.id}`, options);
        else form.post(`/dns-zones/${zone.id}/records`, options);
    };

    const sync = () =>
        router.post(
            `/dns-zones/${zone.id}/sync`,
            {},
            { preserveScroll: true, onStart: () => setSyncing(true), onFinish: () => setSyncing(false) },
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
                            Add Record
                        </Button>
                    </>
                }
            />

            {syncError && <FormErrors errors={{ sync: `Record sync failed. ${syncError}` }} />}
            <FormErrors errors={actionErrors} />

            <Toolbar>
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search Records" />
                <FilterMenu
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
                            { value: 'all', label: 'Any proxy mode' },
                            { value: 'proxied', label: 'Proxied' },
                            { value: 'direct', label: 'DNS only' },
                        ]}
                    />
                )}
                <ToolbarMenu
                    title="Sort by"
                    label={SORTS.find((s) => s.value === sort)?.label}
                    value={sort}
                    onChange={setSort}
                    options={SORTS}
                />
                {chosen.length > 0 && (
                    <ToolbarButton
                        icon={Trash2}
                        label={`Delete ${chosen.length} selected`}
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
                                <Th width={100}>Type</Th>
                                <Th width={260}>Name</Th>
                                <Th>Content</Th>
                                <Th width={90} className="max-md:hidden">
                                    TTL
                                </Th>
                                {cloudflare && (
                                    <Th width={120} className="max-md:hidden">
                                        Proxy
                                    </Th>
                                )}
                                <Th align="right" width={100}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="record" />}
                    >
                        {pagination.paged.map((record) => {
                            const editable = isEditable(record.record_type);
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
                                        </span>
                                    </Td>
                                    <Td muted className="max-md:hidden">
                                        {record.proxied ? 'Auto' : formatTtl(record.ttl)}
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
                                            <RowActions>
                                                <RowAction label="Edit record" onClick={() => open(record)}>
                                                    <Pencil className="size-3.5" />
                                                </RowAction>
                                                <RowAction
                                                    label="Delete record"
                                                    danger
                                                    onClick={() => setDeleteTarget(record)}
                                                >
                                                    <Trash2 className="size-3.5" />
                                                </RowAction>
                                            </RowActions>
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
                        <SheetTitle>{editing ? 'Edit Record' : 'Add Record'}</SheetTitle>
                        <SheetDescription>{zone.name}</SheetDescription>
                    </SheetHeader>

                    <form noValidate onSubmit={submit} autoComplete="off" className="flex min-h-0 flex-1 flex-col">
                        <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                            <WizardField
                                label="Type"
                                required
                                hint={editing ? 'The type cannot be changed after creation.' : undefined}
                            >
                                {editing ? (
                                    <p className="text-sm text-muted-foreground">{type}</p>
                                ) : (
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
                                )}
                            </WizardField>

                            <WizardField
                                label="Name"
                                htmlFor="record-name"
                                hint={
                                    rootCname
                                        ? 'Most providers reject a CNAME at the zone root. Use A/AAAA or a subdomain.'
                                        : 'Use @ for the zone itself.'
                                }
                            >
                                <input
                                    id="record-name"
                                    value={form.data.name}
                                    onChange={(e) => form.setData('name', e.target.value)}
                                    placeholder="www"
                                    className={inputClass}
                                />
                            </WizardField>

                            {parts ? (
                                <WizardField label="Value" required error={form.errors.content}>
                                    <div className="flex flex-wrap gap-2.5">
                                        {PARTS[type].map((part, index) => (
                                            <label
                                                key={part.label}
                                                className={`flex flex-col gap-1 text-xs text-muted-foreground ${part.numeric ? 'w-24' : 'min-w-44 flex-1'}`}
                                            >
                                                <input
                                                    type={part.numeric ? 'number' : 'text'}
                                                    min={part.numeric ? 0 : undefined}
                                                    value={parts[index]}
                                                    onChange={(e) =>
                                                        form.setData(
                                                            'content',
                                                            joinParts(
                                                                type,
                                                                parts.map((old, i) =>
                                                                    i === index ? e.target.value.trim() : old,
                                                                ),
                                                            ),
                                                        )
                                                    }
                                                    placeholder={part.placeholder}
                                                    className={inputClass}
                                                />
                                                {part.label}
                                            </label>
                                        ))}
                                    </div>
                                </WizardField>
                            ) : (
                                <WizardField
                                    label="Value"
                                    htmlFor="record-content"
                                    required
                                    error={form.errors.content}
                                    hint={provider.provider_type === 'ROUTE53' ? 'One value per line.' : undefined}
                                >
                                    <textarea
                                        id="record-content"
                                        value={form.data.content}
                                        onChange={(e) => form.setData('content', e.target.value)}
                                        placeholder={PLACEHOLDERS[type]}
                                        rows={3}
                                        className={`${inputClass} h-auto py-2`}
                                    />
                                </WizardField>
                            )}

                            <WizardField
                                label="TTL (seconds)"
                                htmlFor="record-ttl"
                                optional
                                error={autoTtl ? undefined : form.errors.ttl}
                                hint={autoTtl ? 'Proxied records always use Auto.' : ttlRule.hint}
                            >
                                <input
                                    id="record-ttl"
                                    type="number"
                                    disabled={autoTtl}
                                    value={autoTtl ? '' : form.data.ttl}
                                    onChange={(e) => form.setData('ttl', e.target.value)}
                                    placeholder={autoTtl ? 'Auto' : 'Provider default'}
                                    className={inputClass}
                                />
                            </WizardField>

                            {proxiable && (
                                <label className="flex items-center gap-2 text-sm text-foreground">
                                    <Checkbox
                                        checked={form.data.proxied}
                                        onCheckedChange={(proxied) => form.setData('proxied', proxied)}
                                    />
                                    Proxy through Cloudflare
                                </label>
                            )}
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
