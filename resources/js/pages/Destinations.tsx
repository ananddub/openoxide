import { RowMenu } from '../components/ListKit';
import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { Eye, Filter, EyeOff, HardDrive, Loader2, MoreVertical, Pencil, Plus, Search } from 'lucide-react';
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
    ViewCard,
    CardHeader,
    CardBody,
    CardFooter,
    TestStatusLabel,
    ViewToggle,
    useViewMode,
    FilterMenu,
    ClearFilters,
    TEST_OPTIONS,
    testOutcome,
} from '../components/ListKit';
import { WizardField } from '../components/shared/StepTimeline';
import { FormErrors } from '../components/shared/FormErrors';
import { Button } from '../components/ui/button';
import { Checkbox } from '../components/ui/checkbox';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../components/ui/dropdown';
import { DestinationIcon } from '../components/shared/DestinationIcon';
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
    Chip,
    TestBadge,
} from '../components/ui/table';
import { connectionTestFeedback, savedStatusToTestStatus, type TestStatus } from '../lib/connectionTest';
import {
    TestConnectionButton,
    TestConnectionIcon,
    testConnectionLabel,
} from '../components/shared/TestConnectionButton';
import { SearchSelect } from '../components/ui/search-select';

interface Destination {
    id: number;
    name: string;
    provider: string;
    bucket: string;
    region: string;
    endpoint?: string | null;
    access_key: string;
    encryption_enabled: boolean;
    last_test_status?: string | null;
    last_tested_at?: string | null;
    created_at?: string;
    updated_at?: string;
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
        id: 'backblaze',
        name: 'Backblaze B2',
        defaultRegion: 'us-west-004',
        endpointPlaceholder: 'https://s3.us-west-004.backblazeb2.com',
        endpointHint: 'Use the S3 endpoint shown on the bucket; its region must match the one above.',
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

const FILTER_BRANDS: Record<string, string> = {
    'AWS S3': 'aws',
    'Cloudflare R2': 'r2',
    MinIO: 'minio',
    'S3 Compatible': 'custom',
};

type ProviderFilter = (typeof PROVIDER_FILTERS)[number];

function providerLabel(provider?: string): string {
    if (!provider) return 'S3 Compatible';
    return PROVIDER_LABELS[provider.toLowerCase()] ?? provider.toUpperCase();
}

function destinationLine(d: Destination): string {
    return [d.bucket, d.region, d.endpoint].filter(Boolean).join(' · ');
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
                        <MoreVertical className="size-4" />
                    </Button>
                }
            />
            <DropdownMenuContent align="end" className="w-44">
                <DropdownMenuItem className="gap-2" onClick={onEdit}>
                    <Pencil className="size-3.5" /> Edit Destination
                </DropdownMenuItem>
                <DropdownMenuItem className="gap-2" onClick={onTest}>
                    <TestConnectionIcon testing={false} /> Test connection
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem variant="destructive" className="gap-2" onClick={onDelete}>
                    Delete Destination
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

export default function Destinations({ destinations, keyedIds }: { destinations: Destination[]; keyedIds: number[] }) {
    const [search, setSearch] = useState('');
    const [providerFilter, setProviderFilter] = useState<ProviderFilter>('All');
    const [testFilter, setTestFilter] = useState('all');
    const [view, setView] = useViewMode('destinations', 'grid');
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
        encryption_enabled: false,
        encryption_key: '',
    });

    const testHttp = useHttp<{
        id: number | null;
        provider: string;
        bucket: string;
        region: string;
        endpoint: string;
        access_key: string;
        secret_access_key: string;
    }>({
        id: null,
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
            encryption_enabled: false,
            encryption_key: '',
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
            encryption_enabled: d.encryption_enabled,
            encryption_key: '',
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
                !prev.region || PROVIDERS.some((p) => p.defaultRegion === prev.region)
                    ? (meta?.defaultRegion ?? 'us-east-1')
                    : prev.region,
        }));
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        if (editing) {
            patch(`/destinations/${editing.id}`, {
                onSuccess: () => {
                    setSheetOpen(false);
                },
            });
        } else {
            post('/destinations', {
                onSuccess: () => {
                    setSheetOpen(false);
                },
            });
        }
    };

    const testFormConnection = () => {
        if (!data.bucket.trim() || !data.access_key.trim() || (!editing && !data.secret_access_key.trim())) {
            toast.error('Fill Bucket, Access Key ID, and Secret Access Key first.');
            return;
        }
        setFormTestStatus('testing');
        testHttp.setData({
            id: editing?.id ?? null,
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
                onResult: ({ ok }) =>
                    setCardTestStatus((prev) => ({
                        ...prev,
                        [d.id]: ok ? 'success' : 'failed',
                    })),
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
    const hasStoredKey = !!editing && keyedIds.includes(editing.id);
    const needsKey = data.encryption_enabled && !hasStoredKey;
    const formReady =
        (!needsKey || data.encryption_key.length >= 16) &&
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
                            searchable={false}
                            icon={Filter}
                            title="Provider"
                            active={providerFilter !== 'All'}
                            value={providerFilter}
                            onChange={setProviderFilter}
                            options={PROVIDER_FILTERS.map((f) => ({
                                value: f,
                                label: f === 'All' ? 'All Providers' : f,
                                icon: f === 'All' ? undefined : <DestinationIcon provider={FILTER_BRANDS[f]} />,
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
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground">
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
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground">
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
                                <ViewCard key={d.id}>
                                    <CardHeader
                                        icon={
                                            <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                                <DestinationIcon provider={d.provider} className="size-5" />
                                            </div>
                                        }
                                        title={d.name}
                                        subtitle={
                                            d.encryption_enabled
                                                ? `${providerLabel(d.provider)} · Encrypted`
                                                : providerLabel(d.provider)
                                        }
                                    >
                                        <div className="flex shrink-0 items-center gap-1">
                                            <KebabMenu
                                                onTest={() => testSavedDestination(d)}
                                                onEdit={() => openEdit(d)}
                                                onDelete={() => setDeleteTarget(d)}
                                            />
                                        </div>
                                    </CardHeader>
                                    <CardBody className="font-mono">{destinationLine(d)}</CardBody>
                                    <CardFooter at={d.updated_at ?? d.created_at}>
                                        <TestStatusLabel status={status} />
                                    </CardFooter>
                                </ViewCard>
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
                                <Th align="right" width={64}>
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
                                                    <DestinationIcon provider={d.provider} />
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
                                        <RowMenu
                                            label="Destination"
                                            onEdit={() => openEdit(d)}
                                            onDelete={() => setDeleteTarget(d)}
                                        >
                                            <DropdownMenuItem
                                                disabled={status === 'testing'}
                                                onClick={() => testSavedDestination(d)}
                                                className="gap-2 text-xs"
                                            >
                                                <TestConnectionIcon testing={status === 'testing'} />{' '}
                                                {testConnectionLabel(status === 'testing')}
                                            </DropdownMenuItem>
                                        </RowMenu>
                                    </Td>
                                </Tr>
                            );
                        })}
                    </DataTable>
                )}
            </ListRegion>

            <Sheet
                open={sheetOpen}
                onOpenChange={setSheetOpen}
                onOpenChangeComplete={(open) => {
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
                                    <SearchSelect
                                        aria-label="Provider"
                                        searchPlaceholder="Search providers…"
                                        value={data.provider}
                                        onValueChange={handleProviderChange}
                                        searchable
                                        options={PROVIDERS.map((p) => ({
                                            value: p.id,
                                            label: p.name,
                                            icon: <DestinationIcon provider={p.id} />,
                                        }))}
                                    />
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

                                <div className="flex items-start gap-2.5">
                                    <Checkbox
                                        id="dest-encryption"
                                        className="mt-0.5"
                                        checked={data.encryption_enabled}
                                        onCheckedChange={(checked) => setData('encryption_enabled', checked)}
                                    />
                                    <label htmlFor="dest-encryption" className="flex flex-col gap-1 text-xs">
                                        <span className="font-semibold text-foreground">Encrypt backups</span>
                                        <span className="text-muted-foreground">
                                            New backups are encrypted with rclone crypt before they are uploaded.
                                            {hasStoredKey && ' The saved key is kept, so older backups stay readable.'}
                                        </span>
                                    </label>
                                </div>

                                {needsKey && (
                                    <WizardField
                                        label="Encryption Key"
                                        htmlFor="dest-key"
                                        required
                                        error={errors.encryption_key}
                                        hint="At least 16 characters. It cannot be changed later, and encrypted backups cannot be restored without it — keep a copy outside this panel."
                                    >
                                        <input
                                            id="dest-key"
                                            name="backup_encryption_key"
                                            type={showSecret ? 'text' : 'password'}
                                            autoComplete="new-password"
                                            value={data.encryption_key}
                                            onChange={(e) => setData('encryption_key', e.target.value)}
                                            minLength={16}
                                            className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                            required
                                        />
                                    </WizardField>
                                )}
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
