import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { Eye, Filter, EyeOff, HardDrive, Loader2, MoreHorizontal, Plus, Search } from 'lucide-react';
import { type FormEvent, useMemo, useState } from 'react';
import { toast } from '../lib/toast';
import {
    ConfirmDialog,
    ListRegion,
    SectionHeader,
    Toolbar,
    ToolbarMenu,
    ToolbarSearch,
    ViewGrid,
    ViewToggle,
    FilterMenu,
    ClearFilters,
    TEST_OPTIONS,
    testOutcome,
} from '../components/ListKit';
import { WizardField } from '../components/shared/StepTimeline';
import { FormErrors } from '../components/shared/FormErrors';
import { Button } from '../components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../components/ui/dropdown';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../components/ui/select';
import { DestinationIcon } from '../components/shared/DestinationIcon';
import { IconLabel } from '../components/shared/BrandIcon';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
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
    Chip,
    TestBadge,
} from '../components/ui/table';
import {
    connectionTestFeedback,
    savedStatusToTestStatus,
    statusDotClass,
    type TestStatus,
} from '../lib/connectionTest';
import {
    TestConnectionButton,
    TestConnectionIcon,
    testConnectionLabel,
} from '../components/shared/TestConnectionButton';

interface Destination {
    id: number;
    name: string;
    provider: string;
    bucket: string;
    region: string;
    endpoint?: string | null;
    access_key: string;
    last_test_status?: string | null;
    last_tested_at?: string | null;
}

const PROVIDERS = [
    {
        id: 'aws',
        name: 'AWS S3',
        defaultRegion: 'us-east-1',
        endpointPlaceholder: 'https://s3.amazonaws.com',
        endpointHint: 'Optional for standard AWS S3.',
    },
    {
        id: 'r2',
        name: 'Cloudflare R2',
        defaultRegion: 'auto',
        endpointPlaceholder: 'https://<account_id>.r2.cloudflarestorage.com',
        endpointHint: 'Use your Cloudflare R2 S3 API endpoint with region set to auto.',
    },
    {
        id: 'minio',
        name: 'MinIO',
        defaultRegion: 'us-east-1',
        endpointPlaceholder: 'https://minio.example.com',
        endpointHint: 'Required for self-hosted MinIO (path-style enabled automatically).',
    },
    {
        id: 'digitalocean',
        name: 'DigitalOcean Spaces',
        defaultRegion: 'nyc3',
        endpointPlaceholder: 'https://nyc3.digitaloceanspaces.com',
        endpointHint: 'Use your Spaces regional endpoint (e.g. nyc3, sgp1, fra1).',
    },
    {
        id: 'wasabi',
        name: 'Wasabi',
        defaultRegion: 'us-east-1',
        endpointPlaceholder: 'https://s3.wasabisys.com',
        endpointHint: 'Required for Wasabi buckets.',
    },
    {
        id: 'custom',
        name: 'Custom S3 Compatible',
        defaultRegion: 'us-east-1',
        endpointPlaceholder: 'https://s3.example.com',
        endpointHint: 'Required for any custom S3-compatible host.',
    },
];

const PROVIDER_LABELS: Record<string, string> = {
    aws: 'AWS S3',
    s3: 'AWS S3',
    r2: 'Cloudflare R2',
    cloudflare: 'Cloudflare R2',
    minio: 'MinIO',
    digitalocean: 'DigitalOcean Spaces',
    wasabi: 'Wasabi',
    custom: 'S3 Compatible',
    backblaze: 'Backblaze B2',
};

const PROVIDER_FILTERS = ['All', 'AWS S3', 'Cloudflare R2', 'MinIO', 'S3 Compatible'] as const;

type ProviderFilter = (typeof PROVIDER_FILTERS)[number];

function providerLabel(provider?: string): string {
    if (!provider) return 'S3 Compatible';
    return PROVIDER_LABELS[provider.toLowerCase()] ?? provider.toUpperCase();
}

function destinationLine(d: Destination): string {
    return [d.bucket, d.region, d.endpoint].filter(Boolean).join(' · ');
}

function TestButton({ status, onTest }: { status: TestStatus; onTest: () => void }) {
    const isTesting = status === 'testing';
    return (
        <Button
            type="button"
            variant="ghost"
            size="icon"
            disabled={isTesting}
            onClick={onTest}
            title={testConnectionLabel(isTesting)}
            className="size-7 shrink-0 rounded-md text-muted-foreground hover:text-foreground"
        >
            <TestConnectionIcon testing={isTesting} result={status} />
        </Button>
    );
}

function KebabMenu({ onTest, onEdit, onDelete }: { onTest: () => void; onEdit: () => void; onDelete: () => void }) {
    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        className="size-7 shrink-0 rounded-md text-muted-foreground hover:bg-muted/80 hover:text-foreground focus-visible:ring-0"
                        aria-label="Destination actions"
                    >
                        <MoreHorizontal className="size-4" />
                    </Button>
                }
            />
            <DropdownMenuContent align="end" className="w-44">
                <DropdownMenuItem className="gap-2" onClick={onTest}>
                    <TestConnectionIcon testing={false} /> Test connection
                </DropdownMenuItem>
                <DropdownMenuItem className="gap-2" onClick={onEdit}>
                    Edit Destination
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem variant="destructive" className="gap-2" onClick={onDelete}>
                    Delete Destination
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

export default function Destinations({ destinations }: { destinations: Destination[] }) {
    const [search, setSearch] = useState('');
    const [providerFilter, setProviderFilter] = useState<ProviderFilter>('All');
    const [testFilter, setTestFilter] = useState('all');
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<Destination | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<Destination | null>(null);
    const [showSecret, setShowSecret] = useState(false);
    const [cardTestStatus, setCardTestStatus] = useState<Record<number, TestStatus>>({});
    const [formTestStatus, setFormTestStatus] = useState<TestStatus>(undefined);

    const { data, setData, post, patch, processing, reset, errors } = useForm({
        provider: 'aws',
        name: '',
        bucket: '',
        region: 'us-east-1',
        endpoint: '',
        access_key: '',
        secret_access_key: '',
    });

    const testHttp = useHttp<{
        provider: string;
        bucket: string;
        region: string;
        endpoint: string;
        access_key: string;
        secret_access_key: string;
    }>({
        provider: 'aws',
        bucket: '',
        region: 'us-east-1',
        endpoint: '',
        access_key: '',
        secret_access_key: '',
    });

    const cardTestHttp = useHttp<Record<string, never>>({});

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return destinations.filter((d) => {
            if (testFilter !== 'all' && testOutcome(d.last_test_status) !== testFilter) return false;
            if (q) {
                const matches =
                    d.name.toLowerCase().includes(q) ||
                    d.bucket.toLowerCase().includes(q) ||
                    (d.endpoint ?? '').toLowerCase().includes(q) ||
                    providerLabel(d.provider).toLowerCase().includes(q);
                if (!matches) return false;
            }
            if (providerFilter !== 'All') {
                const label = providerLabel(d.provider);
                if (providerFilter === 'S3 Compatible') {
                    if (label === 'AWS S3' || label === 'Cloudflare R2' || label === 'MinIO') {
                        return false;
                    }
                } else if (label !== providerFilter) {
                    return false;
                }
            }
            return true;
        });
    }, [destinations, search, providerFilter, testFilter]);

    const pagination = usePagination(filtered, 'destinations');

    const openCreate = () => {
        setEditing(null);
        reset();
        setData({
            provider: 'aws',
            name: '',
            bucket: '',
            region: 'us-east-1',
            endpoint: '',
            access_key: '',
            secret_access_key: '',
        });
        setShowSecret(false);
        setFormTestStatus(undefined);
        setSheetOpen(true);
    };

    const openEdit = (d: Destination) => {
        setEditing(d);
        setData({
            provider: d.provider || 'aws',
            name: d.name,
            bucket: d.bucket,
            region: d.region || 'us-east-1',
            endpoint: d.endpoint ?? '',
            access_key: d.access_key,
            secret_access_key: '',
        });
        setShowSecret(false);
        setFormTestStatus(undefined);
        setSheetOpen(true);
    };

    const handleProviderChange = (providerId: string) => {
        const meta = PROVIDERS.find((p) => p.id === providerId);
        setData((prev) => ({
            ...prev,
            provider: providerId,
            region:
                !prev.region || prev.region === 'us-east-1' || prev.region === 'auto' || prev.region === 'nyc3'
                    ? (meta?.defaultRegion ?? 'us-east-1')
                    : prev.region,
        }));
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        if (editing) {
            patch(`/destinations/${editing.id}`, {
                onSuccess: () => {
                    reset();
                    setEditing(null);
                    setSheetOpen(false);
                },
            });
        } else {
            post('/destinations', {
                onSuccess: () => {
                    reset();
                    setSheetOpen(false);
                },
            });
        }
    };

    const testFormConnection = () => {
        if (!data.bucket.trim() || !data.access_key.trim() || !data.secret_access_key.trim()) {
            toast.error('Fill Bucket, Access Key ID, and Secret Access Key first.');
            return;
        }
        setFormTestStatus('testing');
        testHttp.setData({
            provider: data.provider,
            bucket: data.bucket,
            region: data.region || 'us-east-1',
            endpoint: data.endpoint,
            access_key: data.access_key,
            secret_access_key: data.secret_access_key,
        });
        void testHttp.post(
            '/destinations/test',
            connectionTestFeedback({
                successMessage: 'S3 Storage Destination connection test passed!',
                failureMessage: 'S3 connection test failed.',
                fixedSuccessMessage: true,
                onResult: ({ ok }) => setFormTestStatus(ok ? 'success' : 'failed'),
            }),
        );
    };

    const testSavedDestination = (d: Destination) => {
        setCardTestStatus((prev) => ({ ...prev, [d.id]: 'testing' }));
        void cardTestHttp.post(
            `/destinations/${d.id}/test`,
            connectionTestFeedback({
                successMessage: 'S3 destination connection test passed!',
                failureMessage: 'S3 connection test failed.',
                fixedSuccessMessage: true,
                onResult: ({ ok }) => setCardTestStatus((prev) => ({ ...prev, [d.id]: ok ? 'success' : 'failed' })),
            }),
        );
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        router.delete(`/destinations/${deleteTarget.id}`, {
            onFinish: () => setDeleteTarget(null),
        });
    };

    const hasFilters = search.trim().length > 0 || providerFilter !== 'All';
    const selectedProviderMeta = PROVIDERS.find((p) => p.id === data.provider) ?? PROVIDERS[0];
    const formReady =
        !!data.name.trim() &&
        !!data.bucket.trim() &&
        !!data.access_key.trim() &&
        (!!editing || !!data.secret_access_key.trim());

    return (
        <>
            <Head title="S3 Destinations" />
            <SectionHeader
                title="S3 Destinations"
                description="S3-compatible buckets used for application backups and volume snapshots."
                action={
                    <Button onClick={openCreate} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        New Destination
                    </Button>
                }
            />

            <Toolbar
                action={
                    <div className="flex items-center gap-2">
                        <ToolbarMenu
                            icon={Filter}
                            title="Provider"
                            active={providerFilter !== 'All'}
                            label={providerFilter === 'All' ? 'All Providers' : providerFilter}
                            value={providerFilter}
                            onChange={setProviderFilter}
                            options={PROVIDER_FILTERS.map((f) => ({
                                value: f,
                                label: f === 'All' ? 'All Providers' : f,
                            }))}
                        />
                        <ViewToggle view={view} onChange={setView} />
                    </div>
                }
            >
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search Destinations" />
                <FilterMenu
                    title="Connection test"
                    value={testFilter}
                    onChange={setTestFilter}
                    options={TEST_OPTIONS}
                />
                {(search || providerFilter !== 'All' || testFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setProviderFilter('All');
                            setTestFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {destinations.length === 0 ? (
                    <div className="flex flex-col items-center justify-center rounded-xl border bg-card p-12 text-center">
                        <HardDrive className="mb-4 size-10 text-muted-foreground/40" />
                        <h3 className="mb-2 text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No S3 destinations yet
                        </h3>
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground/70">
                            Connect an S3-compatible bucket — AWS, R2, MinIO, Spaces — to enable backups and volume
                            snapshots.
                        </p>
                        <Button onClick={openCreate} className="mt-4 h-9 gap-1.5 text-xs font-semibold">
                            <Plus className="size-3.5" />
                            New Destination
                        </Button>
                    </div>
                ) : filtered.length === 0 ? (
                    <div className="flex flex-col items-center justify-center gap-3 rounded-xl border bg-card p-12 text-center">
                        <Search className="size-10 text-muted-foreground/40" />
                        <h3 className="text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No matching destinations found
                        </h3>
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground/70">
                            Try adjusting your search keywords or clearing the provider filter.
                        </p>
                        {hasFilters && (
                            <Button
                                variant="ghost"
                                onClick={() => {
                                    setSearch('');
                                    setProviderFilter('All');
                                    setTestFilter('all');
                                }}
                                className="mt-4 text-xs font-semibold text-primary"
                            >
                                Clear All Filters
                            </Button>
                        )}
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((d) => {
                            const status = cardTestStatus[d.id] ?? savedStatusToTestStatus(d.last_test_status);
                            return (
                                <div
                                    key={d.id}
                                    className="group flex min-h-[88px] flex-col justify-between gap-3 rounded-lg border bg-card p-4 transition-colors hover:bg-accent/30"
                                >
                                    <div className="flex min-w-0 items-start gap-3">
                                        <div className="relative shrink-0">
                                            <div className="flex size-9 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                                <HardDrive className="size-4" />
                                            </div>
                                            <span
                                                aria-hidden
                                                className={`absolute -right-0.5 -bottom-0.5 size-2.5 rounded-full border-2 border-background ${statusDotClass(status)}`}
                                            />
                                        </div>
                                        <div className="min-w-0 flex-1">
                                            <span className="block truncate text-sm font-medium text-foreground">
                                                {d.name}
                                            </span>
                                            <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
                                                {destinationLine(d)}
                                            </p>
                                        </div>
                                    </div>

                                    <div className="flex items-center justify-between gap-2">
                                        <span className="shrink-0 rounded bg-muted/50 px-1.5 py-0.5 font-mono text-[10px] font-medium text-muted-foreground">
                                            {providerLabel(d.provider)}
                                        </span>
                                        <div className="flex shrink-0 items-center gap-1">
                                            <TestButton status={status} onTest={() => testSavedDestination(d)} />
                                            <KebabMenu
                                                onTest={() => testSavedDestination(d)}
                                                onEdit={() => openEdit(d)}
                                                onDelete={() => setDeleteTarget(d)}
                                            />
                                        </div>
                                    </div>
                                </div>
                            );
                        })}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="destinations"
                        head={
                            <>
                                <Th first>Name</Th>
                                <Th width={180} className="max-md:hidden">
                                    Provider
                                </Th>
                                <Th width={140}>Status</Th>
                                <Th align="right" width={100}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="destination" />}
                    >
                        {pagination.paged.map((d) => {
                            const status = cardTestStatus[d.id] ?? savedStatusToTestStatus(d.last_test_status);
                            return (
                                <Tr key={d.id} onClick={() => openEdit(d)}>
                                    <Td first>
                                        <CellTitle
                                            icon={
                                                <CellIcon>
                                                    <HardDrive className="size-4" />
                                                </CellIcon>
                                            }
                                            title={d.name}
                                            subtitle={destinationLine(d)}
                                            mono
                                        />
                                    </Td>
                                    <Td className="max-md:hidden">
                                        <Chip>{providerLabel(d.provider)}</Chip>
                                    </Td>
                                    <Td>
                                        <TestBadge status={status} />
                                    </Td>
                                    <Td align="right">
                                        <RowActions>
                                            <RowAction
                                                label={testConnectionLabel(status === 'testing')}
                                                disabled={status === 'testing'}
                                                onClick={() => testSavedDestination(d)}
                                            >
                                                <TestConnectionIcon testing={status === 'testing'} />
                                            </RowAction>
                                            <KebabMenu
                                                onTest={() => testSavedDestination(d)}
                                                onEdit={() => openEdit(d)}
                                                onDelete={() => setDeleteTarget(d)}
                                            />
                                        </RowActions>
                                    </Td>
                                </Tr>
                            );
                        })}
                    </DataTable>
                )}
            </ListRegion>

            <Sheet
                open={sheetOpen}
                onOpenChange={(open) => {
                    setSheetOpen(open);
                    if (!open) {
                        reset();
                        setEditing(null);
                        setFormTestStatus(undefined);
                    }
                }}
            >
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>{editing ? 'Edit Destination' : 'New S3 Destination'}</SheetTitle>
                        <SheetDescription>Backups and volume snapshots go to an S3-compatible bucket.</SheetDescription>
                    </SheetHeader>

                    <form
                        id="destination-sheet-form"
                        onSubmit={submit}
                        autoComplete="off"
                        className="flex min-h-0 flex-1 flex-col"
                    >
                        <div className="flex-1 overflow-y-auto px-6 py-6">
                            <div className="flex flex-col gap-5">
                                <WizardField label="Provider" hint="Where the backups live.">
                                    <Select
                                        value={data.provider}
                                        onValueChange={(v) => handleProviderChange(v ?? 'aws')}
                                    >
                                        <SelectTrigger className="h-9 w-full rounded-md bg-background">
                                            <SelectValue>
                                                <IconLabel
                                                    icon={<DestinationIcon provider={selectedProviderMeta.id} />}
                                                >
                                                    {selectedProviderMeta.name}
                                                </IconLabel>
                                            </SelectValue>
                                        </SelectTrigger>
                                        <SelectContent className="bg-card">
                                            {PROVIDERS.map((p) => (
                                                <SelectItem key={p.id} value={p.id}>
                                                    <IconLabel icon={<DestinationIcon provider={p.id} />}>
                                                        {p.name}
                                                    </IconLabel>
                                                </SelectItem>
                                            ))}
                                        </SelectContent>
                                    </Select>
                                </WizardField>

                                <WizardField label="Name" htmlFor="dest-name" required>
                                    <input
                                        id="dest-name"
                                        name="destination_name"
                                        type="text"
                                        autoComplete="off"
                                        value={data.name}
                                        onChange={(e) => setData('name', e.target.value)}
                                        placeholder="Nightly backups bucket"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground focus:border-ring focus:outline-none"
                                        required
                                        autoFocus
                                    />
                                </WizardField>

                                <WizardField label="Bucket" htmlFor="dest-bucket" required>
                                    <input
                                        id="dest-bucket"
                                        name="s3_bucket"
                                        type="text"
                                        autoComplete="off"
                                        value={data.bucket}
                                        onChange={(e) => setData('bucket', e.target.value)}
                                        placeholder="my-bucket-name"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                        required
                                    />
                                </WizardField>

                                <WizardField
                                    label="Region"
                                    htmlFor="dest-region"
                                    optional
                                    hint={
                                        <>
                                            Used when signing requests —{' '}
                                            <code className="font-mono text-foreground">us-east-1</code> for AWS,{' '}
                                            <code className="font-mono text-foreground">auto</code> for R2.
                                        </>
                                    }
                                >
                                    <input
                                        id="dest-region"
                                        name="s3_region"
                                        type="text"
                                        autoComplete="off"
                                        value={data.region}
                                        onChange={(e) => setData('region', e.target.value)}
                                        placeholder="us-east-1"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                    />
                                </WizardField>

                                <WizardField
                                    label="Endpoint"
                                    htmlFor="dest-endpoint"
                                    optional={data.provider === 'aws'}
                                    required={data.provider !== 'aws'}
                                    hint={selectedProviderMeta.endpointHint}
                                >
                                    <input
                                        id="dest-endpoint"
                                        name="s3_endpoint"
                                        type="text"
                                        autoComplete="off"
                                        value={data.endpoint}
                                        onChange={(e) => setData('endpoint', e.target.value)}
                                        placeholder={selectedProviderMeta.endpointPlaceholder}
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                    />
                                </WizardField>

                                <WizardField label="Access Key ID" htmlFor="dest-ak" required>
                                    <input
                                        id="dest-ak"
                                        name="s3_access_key"
                                        type="text"
                                        autoComplete="off"
                                        value={data.access_key}
                                        onChange={(e) => setData('access_key', e.target.value)}
                                        placeholder="AKIAIOSFODNN7EXAMPLE"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                        required
                                    />
                                </WizardField>

                                <WizardField
                                    label="Secret Access Key"
                                    htmlFor="dest-sk"
                                    required={!editing}
                                    optional={!!editing}
                                    hint={
                                        editing ? 'Leave blank to keep the existing encrypted secret key.' : undefined
                                    }
                                >
                                    <div className="relative flex w-full items-center">
                                        <input
                                            id="dest-sk"
                                            name="s3_secret_access_key"
                                            type={showSecret ? 'text' : 'password'}
                                            autoComplete="new-password"
                                            value={data.secret_access_key}
                                            onChange={(e) => setData('secret_access_key', e.target.value)}
                                            placeholder="Secret Access Key"
                                            className="h-9 w-full rounded-md border border-input bg-card pr-10 pl-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                            required={!editing}
                                        />
                                        <button
                                            type="button"
                                            aria-label={showSecret ? 'Hide secret key' : 'Show secret key'}
                                            onClick={() => setShowSecret((v) => !v)}
                                            className="absolute right-2 flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted/50 hover:text-foreground"
                                        >
                                            {showSecret ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                                        </button>
                                    </div>
                                </WizardField>
                            </div>
                        </div>

                        <FormErrors errors={errors} />
                        <SheetFooter className="flex-wrap justify-between">
                            <TestConnectionButton
                                testing={formTestStatus === 'testing'}
                                result={formTestStatus}
                                onClick={testFormConnection}
                            />
                            <Button type="submit" form="destination-sheet-form" disabled={processing || !formReady}>
                                {processing ? (
                                    <>
                                        <Loader2 className="mr-2 size-4 animate-spin" />
                                        Saving…
                                    </>
                                ) : editing ? (
                                    'Save Changes'
                                ) : (
                                    'Create'
                                )}
                            </Button>
                        </SheetFooter>
                    </form>
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                title="Delete S3 Destination"
                description={
                    deleteTarget
                        ? `Delete destination "${deleteTarget.name}" (${deleteTarget.bucket})? Backups using this destination will stop.`
                        : ''
                }
                confirmLabel="Delete"
                onConfirm={confirmDelete}
            />
        </>
    );
}
