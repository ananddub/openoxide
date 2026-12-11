import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { Globe, Loader2, Pencil, Plus, Trash2 } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import {
    ConfirmDialog,
    ListRegion,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    FilterMenu,
    ClearFilters,
    ToolbarMenu,
    ViewGrid,
    ViewCard,
    CardHeader,
    CardBody,
    CardFooter,
    CardMenu,
    ViewToggle,
    TestStatusLabel,
    TEST_OPTIONS,
    testOutcome,
} from '../components/ListKit';
import {
    DNS_PROVIDER_OPTIONS,
    DNS_PROVIDERS,
    type DnsProvider,
    inputClass,
    OVH_REGIONS,
    ProviderLogo,
    providerLabel,
    SETUP_GUIDES,
} from '../components/shared/dns';
import { FormErrors } from '../components/shared/FormErrors';
import { WizardField } from '../components/shared/StepTimeline';
import { Button } from '../components/ui/button';
import { DropdownMenuItem } from '../components/ui/dropdown';
import { SearchSelect } from '../components/ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import {
    CellIcon,
    CellTitle,
    Chip,
    DataTable,
    PaginationFooter,
    RowAction,
    RowActions,
    TableEmpty,
    Td,
    TestBadge,
    Th,
    Tr,
    usePagination,
} from '../components/ui/table';
import {
    savedStatusToTestStatus,
    toastConnectionTestResult,
    type ConnectionTestResult,
    type TestStatus,
} from '../lib/connectionTest';
import {
    TestConnectionButton,
    TestConnectionIcon,
    testConnectionLabel,
} from '../components/shared/TestConnectionButton';

export default function DnsProviders({
    providers,
    public_configs: publicConfigs,
}: {
    providers: DnsProvider[];
    public_configs: Record<number, Record<string, string>>;
}) {
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [sort, setSort] = useState<'newest' | 'name'>('newest');
    const [search, setSearch] = useState('');
    const [typeFilter, setTypeFilter] = useState('all');
    const [testFilter, setTestFilter] = useState('all');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<DnsProvider | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<DnsProvider | null>(null);
    const [credentials, setCredentials] = useState<Record<string, string>>({});
    const [testing, setTesting] = useState<Record<number, TestStatus>>({});

    const form = useForm({ name: '', provider_type: 'CLOUDFLARE' });
    const formTest = useHttp<{ provider_type: string; config_json: string }, ConnectionTestResult>({
        provider_type: '',
        config_json: '',
    });
    const savedTest = useHttp<Record<string, never>, ConnectionTestResult>({});

    const query = search.trim().toLowerCase();
    const filtered = providers.filter(
        (p) =>
            (typeFilter === 'all' || p.provider_type === typeFilter) &&
            (testFilter === 'all' || testOutcome(p.last_test_status) === testFilter) &&
            `${p.name} ${providerLabel(p.provider_type)}`.toLowerCase().includes(query),
    );
    if (sort === 'name') filtered.sort((a, b) => a.name.localeCompare(b.name));
    const pagination = usePagination(filtered, 'dns-providers');
    const guide = SETUP_GUIDES[form.data.provider_type];
    const fields = DNS_PROVIDERS.find((p) => p.value === form.data.provider_type)?.fields ?? [];
    const errors = form.errors as Record<string, string | undefined>;

    const open = (provider: DnsProvider | null) => {
        setEditing(provider);
        // Only identifiers come back from the server; secrets stay blank.
        setCredentials(provider ? { ...publicConfigs[provider.id] } : {});
        form.clearErrors();
        form.setData({
            name: provider?.name ?? '',
            provider_type: provider?.provider_type ?? 'CLOUDFLARE',
        });
        setSheetOpen(true);
    };

    const submit = (event: FormEvent) => {
        event.preventDefault();
        form.transform((data) => ({
            ...data,
            config_json: JSON.stringify(credentials),
        }));
        const options = {
            preserveState: true,
            onSuccess: () => setSheetOpen(false),
        };
        if (editing) form.patch(`/dns-providers/${editing.id}`, options);
        else form.post('/dns-providers', options);
    };

    const testForm = () => {
        formTest.transform(() => ({
            provider_type: form.data.provider_type,
            config_json: JSON.stringify(credentials),
        }));
        const url = editing ? `/dns-providers/${editing.id}/test` : '/dns-providers/test';
        void formTest.post(url, { onSuccess: toastConnectionTestResult });
    };

    const testSaved = (provider: DnsProvider) => {
        setTesting((current) => ({ ...current, [provider.id]: 'testing' }));
        void savedTest.post(`/dns-providers/${provider.id}/test`, {
            onSuccess: (result) => {
                setTesting((current) => ({
                    ...current,
                    [provider.id]: result.ok ? 'success' : 'failed',
                }));
                toastConnectionTestResult(result);
            },
        });
    };

    return (
        <>
            <Head title="DNS Providers" />
            <SectionHeader
                title="DNS Providers"
                description="Connect a DNS account to manage its zones and records from here."
                action={
                    <Button onClick={() => open(null)} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        New DNS Provider
                    </Button>
                }
            />

            <Toolbar action={<ViewToggle view={view} onChange={setView} />}>
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search DNS Providers" />
                <FilterMenu
                    title="Provider"
                    value={typeFilter}
                    onChange={setTypeFilter}
                    options={[{ value: 'all', label: 'All providers' }, ...DNS_PROVIDER_OPTIONS]}
                />
                <FilterMenu
                    title="Connection test"
                    value={testFilter}
                    onChange={setTestFilter}
                    options={TEST_OPTIONS}
                />
                <ToolbarMenu
                    title="Sort by"
                    value={sort}
                    onChange={setSort}
                    options={[
                        { value: 'newest', label: 'Newest' },
                        { value: 'name', label: 'Name' },
                    ]}
                />
                {(search || typeFilter !== 'all' || testFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setTypeFilter('all');
                            setTestFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <TableEmpty
                        icon={<Globe className="size-8" />}
                        title={providers.length === 0 ? 'No DNS providers yet' : 'No matching providers'}
                        hint="Cloudflare, Route 53, Hostinger, Porkbun, Infomaniak, OVHcloud and Spaceship are supported."
                    />
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((p) => {
                            const status = testing[p.id] ?? savedStatusToTestStatus(p.last_test_status);
                            return (
                                <ViewCard key={p.id}>
                                    <CardHeader
                                        icon={
                                            <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                                <ProviderLogo type={p.provider_type} />
                                            </div>
                                        }
                                        title={p.name}
                                        subtitle={providerLabel(p.provider_type)}
                                    >
                                        <CardMenu
                                            label={p.name}
                                            onEdit={() => open(p)}
                                            onDelete={() => setDeleteTarget(p)}
                                        >
                                            <DropdownMenuItem
                                                disabled={status === 'testing'}
                                                onClick={() => testSaved(p)}
                                                className="gap-2 text-xs"
                                            >
                                                <TestConnectionIcon testing={status === 'testing'} />{' '}
                                                {testConnectionLabel(status === 'testing')}
                                            </DropdownMenuItem>
                                        </CardMenu>
                                    </CardHeader>
                                    <CardBody>
                                        <button
                                            type="button"
                                            onClick={() => router.visit(`/dns-providers/${p.id}`)}
                                            className="cursor-pointer hover:text-foreground hover:underline"
                                        >
                                            {p.zones_count ?? 0} {(p.zones_count ?? 0) === 1 ? 'zone' : 'zones'}
                                        </button>
                                    </CardBody>
                                    <CardFooter at={p.updated_at ?? p.created_at}>
                                        <TestStatusLabel status={status} />
                                    </CardFooter>
                                </ViewCard>
                            );
                        })}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="dns-providers"
                        head={
                            <>
                                <Th first>Name</Th>
                                <Th width={180} className="max-md:hidden">
                                    Provider
                                </Th>
                                <Th width={110}>Zones</Th>
                                <Th width={140}>Status</Th>
                                <Th align="right" width={140}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="provider" />}
                    >
                        {pagination.paged.map((p) => {
                            const status = testing[p.id] ?? savedStatusToTestStatus(p.last_test_status);
                            return (
                                <Tr key={p.id} onClick={() => router.visit(`/dns-providers/${p.id}`)}>
                                    <Td first>
                                        <CellTitle
                                            icon={
                                                <CellIcon>
                                                    <ProviderLogo type={p.provider_type} />
                                                </CellIcon>
                                            }
                                            title={p.name}
                                        />
                                    </Td>
                                    <Td className="max-md:hidden">
                                        <Chip>{providerLabel(p.provider_type)}</Chip>
                                    </Td>
                                    <Td muted>{p.zones_count ?? 0}</Td>
                                    <Td>
                                        <TestBadge status={status} />
                                    </Td>
                                    <Td align="right">
                                        <RowActions>
                                            <RowAction
                                                label={testConnectionLabel(status === 'testing')}
                                                disabled={status === 'testing'}
                                                onClick={() => testSaved(p)}
                                            >
                                                <TestConnectionIcon testing={status === 'testing'} />
                                            </RowAction>
                                            <RowAction label="Edit provider" onClick={() => open(p)}>
                                                <Pencil className="size-3.5" />
                                            </RowAction>
                                            <RowAction
                                                label="Delete provider"
                                                danger
                                                onClick={() => setDeleteTarget(p)}
                                            >
                                                <Trash2 className="size-3.5" />
                                            </RowAction>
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
                        <SheetTitle>{editing ? 'Edit DNS Provider' : 'New DNS Provider'}</SheetTitle>
                        <SheetDescription>Credentials are stored encrypted and never shown again.</SheetDescription>
                    </SheetHeader>

                    <form onSubmit={submit} autoComplete="off" className="flex min-h-0 flex-1 flex-col">
                        <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                            <WizardField label="Provider" required>
                                {editing ? (
                                    <p className="text-sm text-muted-foreground">
                                        {providerLabel(editing.provider_type)}
                                    </p>
                                ) : (
                                    <SearchSelect
                                        aria-label="Provider"
                                        options={DNS_PROVIDER_OPTIONS}
                                        value={form.data.provider_type}
                                        onValueChange={(value) => {
                                            form.setData('provider_type', value);
                                            setCredentials({});
                                        }}
                                    />
                                )}
                            </WizardField>

                            <div className="rounded-md border bg-muted/30 px-3 py-2.5 text-xs leading-relaxed text-muted-foreground">
                                <p>
                                    {guide.text}{' '}
                                    {guide.url && (
                                        <a
                                            href={guide.url}
                                            target="_blank"
                                            rel="noreferrer"
                                            className="font-medium text-foreground underline underline-offset-2"
                                        >
                                            Open {providerLabel(form.data.provider_type)}
                                        </a>
                                    )}
                                </p>
                                {guide.scopes && (
                                    <ul className="mt-1.5 list-disc pl-4">
                                        {guide.scopes.map((scope) => (
                                            <li key={scope}>
                                                <code className="text-foreground">{scope}</code>
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </div>

                            <WizardField label="Name" htmlFor="dns-name" required>
                                <input
                                    id="dns-name"
                                    value={form.data.name}
                                    onChange={(e) => form.setData('name', e.target.value)}
                                    placeholder="production-dns"
                                    className={inputClass}
                                    required
                                />
                            </WizardField>

                            {form.data.provider_type === 'OVH' && (
                                <WizardField label="API Region">
                                    <SearchSelect
                                        aria-label="API Region"
                                        options={OVH_REGIONS}
                                        value={credentials.endpoint ?? 'ovh-eu'}
                                        onValueChange={(endpoint) => setCredentials({ ...credentials, endpoint })}
                                    />
                                </WizardField>
                            )}

                            {fields.map((field) => (
                                <WizardField
                                    key={field.key}
                                    label={field.label}
                                    htmlFor={`dns-${field.key}`}
                                    required={!editing}
                                    hint={editing && field.secret ? 'Leave blank to keep the stored value.' : undefined}
                                >
                                    <input
                                        id={`dns-${field.key}`}
                                        type={field.secret ? 'password' : 'text'}
                                        autoComplete={field.secret ? 'new-password' : 'off'}
                                        value={credentials[field.key] ?? ''}
                                        onChange={(e) =>
                                            setCredentials({
                                                ...credentials,
                                                [field.key]: e.target.value,
                                            })
                                        }
                                        className={inputClass}
                                        required={!editing}
                                    />
                                </WizardField>
                            ))}
                        </div>
                        <FormErrors errors={errors} />

                        <SheetFooter className="justify-between">
                            <TestConnectionButton
                                testing={formTest.processing}
                                // When editing, blank secrets fall back to the stored ones.
                                disabled={formTest.processing || (!editing && fields.some((f) => !credentials[f.key]))}
                                onClick={testForm}
                            />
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
                title="Delete DNS Provider"
                description={`Delete "${deleteTarget?.name ?? ''}"? Its cached zones are removed here; records at the provider stay as they are.`}
                confirmLabel="Delete"
                onConfirm={() =>
                    deleteTarget &&
                    router.delete(`/dns-providers/${deleteTarget.id}`, {
                        onFinish: () => setDeleteTarget(null),
                    })
                }
            />
        </>
    );
}
