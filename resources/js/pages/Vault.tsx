import { Head, router, useForm, useHttp } from '@inertiajs/react';
import {
    Check,
    Copy,
    Eye,
    EyeOff,
    KeyRound,
    Loader2,
    MoreHorizontal,
    Pencil,
    Plus,
    Search,
    Filter,
    Trash2,
} from 'lucide-react';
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
import { type Brand, BrandIcon, IconLabel } from '../components/shared/BrandIcon';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { copyText } from '../lib/clipboard';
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

interface VaultProvider {
    id: number;
    name: string;
    provider_type: string;
    api_url?: string | null;
    namespace?: string | null;
    config_json?: string | null;
    last_test_status?: string | null;
    last_tested_at?: string | null;
}

const VAULT_PROVIDERS = [
    {
        id: 'HASHICORP',
        label: 'HashiCorp Vault / OpenBao',
        chip: 'HashiCorp Vault',
        brand: { slug: 'vault', mono: true, fallback: KeyRound },
    },
    { id: 'DOPPLER', label: 'Doppler', chip: 'Doppler', brand: { slug: 'doppler', fallback: KeyRound } },
    {
        id: 'INFISICAL',
        label: 'Infisical',
        chip: 'Infisical',
        brand: { slug: 'infisical', dark: true, fallback: KeyRound },
    },
    {
        id: 'AWS',
        label: 'AWS Secrets Manager',
        chip: 'AWS Secrets Manager',
        brand: { slug: 'amazon-web-services', dark: true, fallback: KeyRound },
    },
    {
        id: 'AWS_PARAMETER_STORE',
        label: 'AWS Parameter Store',
        chip: 'AWS Parameter Store',
        brand: { slug: 'amazon-web-services', dark: true, fallback: KeyRound },
    },
    {
        id: 'AZURE',
        label: 'Azure Key Vault',
        chip: 'Azure Key Vault',
        brand: { slug: 'azure-key-vaults', fallback: KeyRound },
    },
    {
        id: 'SCALEWAY',
        label: 'Scaleway Secret Manager',
        chip: 'Scaleway Secret Manager',
        brand: { slug: 'scaleway', fallback: KeyRound },
    },
] satisfies { id: string; label: string; chip: string; brand: Brand }[];

const VAULT_FIELD_DEFINITIONS: Record<string, Array<[string, string, string]>> = {
    INFISICAL: [
        ['siteUrl', 'Site URL', 'https://app.infisical.com'],
        ['clientId', 'Client ID', 'Universal Auth client ID'],
        ['clientSecret', 'Client Secret', 'Universal Auth client secret'],
        ['projectId', 'Project ID', 'Infisical project ID'],
        ['environmentSlug', 'Environment', 'prod'],
        ['secretPath', 'Secret Path', '/'],
    ],
    AWS: [
        ['region', 'Region', 'us-east-1'],
        ['accessKeyId', 'Access Key ID', 'AKIA...'],
        ['secretAccessKey', 'Secret Access Key', 'Secret access key'],
        ['endpoint', 'Endpoint (optional)', 'https://...'],
    ],
    AWS_PARAMETER_STORE: [
        ['region', 'Region', 'us-east-1'],
        ['accessKeyId', 'Access Key ID', 'AKIA...'],
        ['secretAccessKey', 'Secret Access Key', 'Secret access key'],
        ['parameterPath', 'Path Prefix (optional)', '/myapp — parameter discovery root'],
        ['endpoint', 'Endpoint (optional)', 'https://...'],
    ],
    DOPPLER: [
        ['project', 'Project (optional)', 'Doppler project'],
        ['config', 'Config (optional)', 'Doppler config'],
    ],
    AZURE: [
        ['vaultUri', 'Vault URI', 'https://my-vault.vault.azure.net'],
        ['tenantId', 'Tenant ID', 'Azure tenant ID'],
        ['clientId', 'Client ID', 'Application client ID'],
        ['clientSecret', 'Client Secret', 'Application client secret'],
    ],
    SCALEWAY: [
        ['region', 'Region', 'fr-par'],
        ['projectId', 'Project ID', 'Scaleway project ID'],
        ['secretKey', 'Secret Key', 'Scaleway secret key'],
        ['apiUrl', 'API URL (optional)', 'https://api.scaleway.com'],
    ],
};

function getProviderLabel(type: string): string {
    const found = VAULT_PROVIDERS.find((p) => p.id === type.toUpperCase());
    return found?.chip ?? type;
}

function vaultReferenceSyntax(name: string, secret = '<path>:<field>'): string {
    return `\${{vault.${name || '<name>'}.${secret}}}`;
}

function isSecretField(name: string): boolean {
    return name.toLowerCase().includes('secret') || name === 'secretKey';
}

function getTokenLabel(type: string): string {
    if (type === 'DOPPLER') return 'Service Token';
    if (type === 'HASHICORP') return 'Vault Token';
    return 'Authentication Secret';
}

export default function Vault({ providers }: { providers: VaultProvider[] }) {
    const [search, setSearch] = useState('');
    const [typeFilter, setTypeFilter] = useState('All');
    const [testFilter, setTestFilter] = useState('all');
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<VaultProvider | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<VaultProvider | null>(null);
    const [copiedId, setCopiedId] = useState<number | null>(null);
    const [showToken, setShowToken] = useState(false);
    const [cardTestStatus, setCardTestStatus] = useState<Record<number, TestStatus>>({});
    const [formTestStatus, setFormTestStatus] = useState<TestStatus>(undefined);
    const [mount, setMount] = useState('secret');
    const [extraFields, setExtraFields] = useState<Record<string, string>>({});

    const { data, setData, post, patch, processing, reset, errors } = useForm({
        name: '',
        provider_type: 'HASHICORP',
        api_url: '',
        auth_token: '',
        namespace: '',
        config_json: '{}',
    });

    const testHttp = useHttp<{
        provider_type: string;
        api_url: string;
        auth_token: string;
        namespace: string;
    }>({
        provider_type: 'HASHICORP',
        api_url: '',
        auth_token: '',
        namespace: '',
    });

    const cardTestHttp = useHttp<Record<string, never>>({});

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return providers.filter((p) => {
            if (testFilter !== 'all' && testOutcome(p.last_test_status) !== testFilter) return false;
            if (typeFilter !== 'All' && p.provider_type !== typeFilter) return false;
            if (!q) return true;
            return [p.name, p.api_url, p.namespace, getProviderLabel(p.provider_type)]
                .filter(Boolean)
                .join(' ')
                .toLowerCase()
                .includes(q);
        });
    }, [providers, search, typeFilter, testFilter]);

    const buildConfigJson = (type: string, currentMount: string, fields: Record<string, string>) => {
        if (type === 'HASHICORP') {
            return JSON.stringify({ mount: currentMount.trim() || 'secret' });
        }
        return JSON.stringify(fields);
    };

    const pagination = usePagination(filtered, 'vault-providers');

    const openCreate = () => {
        setEditing(null);
        reset();
        setMount('secret');
        setExtraFields({});
        setData({
            name: '',
            provider_type: 'HASHICORP',
            api_url: '',
            auth_token: '',
            namespace: '',
            config_json: JSON.stringify({ mount: 'secret' }),
        });
        setShowToken(false);
        setFormTestStatus(undefined);
        setSheetOpen(true);
    };

    const openEdit = (p: VaultProvider) => {
        setEditing(p);
        let parsed: Record<string, string> = {};
        try {
            parsed = JSON.parse(p.config_json || '{}');
        } catch {
            parsed = {};
        }
        setMount(parsed.mount || 'secret');
        setExtraFields(parsed);
        setData({
            name: p.name,
            provider_type: p.provider_type || 'HASHICORP',
            api_url: p.api_url ?? '',
            auth_token: '',
            namespace: p.namespace ?? '',
            config_json: p.config_json ?? '{}',
        });
        setShowToken(false);
        setFormTestStatus(undefined);
        setSheetOpen(true);
    };

    const handleCopySyntax = async (p: VaultProvider) => {
        if (!(await copyText(vaultReferenceSyntax(p.name)))) return;
        setCopiedId(p.id);
        toast.success('Reference syntax copied to clipboard!');
        setTimeout(() => setCopiedId(null), 2000);
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        const nextConfig = buildConfigJson(data.provider_type, mount, extraFields);
        setData('config_json', nextConfig);
        if (editing) {
            patch(`/vault-providers/${editing.id}`, {
                onSuccess: () => {
                    reset();
                    setEditing(null);
                    setSheetOpen(false);
                },
            });
        } else {
            post('/vault-providers', {
                onSuccess: () => {
                    reset();
                    setSheetOpen(false);
                },
            });
        }
    };

    const testFormConnection = () => {
        setFormTestStatus('testing');
        testHttp.setData({
            provider_type: data.provider_type,
            api_url: data.api_url || extraFields.siteUrl || '',
            auth_token: data.auth_token,
            namespace: data.namespace,
        });
        void testHttp.post(
            '/vault-providers/test',
            connectionTestFeedback({
                successMessage: 'Vault provider connection test passed!',
                failureMessage: 'Vault connection test failed.',
                fixedSuccessMessage: true,
                onResult: ({ ok }) => setFormTestStatus(ok ? 'success' : 'failed'),
            }),
        );
    };

    const testSavedProvider = (p: VaultProvider) => {
        setCardTestStatus((prev) => ({ ...prev, [p.id]: 'testing' }));
        void cardTestHttp.post(
            `/vault-providers/${p.id}/test`,
            connectionTestFeedback({
                successMessage: `${p.name} reachable`,
                failureMessage: 'Vault connection test failed.',
                fixedSuccessMessage: true,
                onResult: ({ ok }) => setCardTestStatus((prev) => ({ ...prev, [p.id]: ok ? 'success' : 'failed' })),
            }),
        );
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        router.delete(`/vault-providers/${deleteTarget.id}`, {
            onFinish: () => setDeleteTarget(null),
        });
    };

    const hasFilters = search.trim().length > 0 || typeFilter !== 'All';
    const dynamicDefs = VAULT_FIELD_DEFINITIONS[data.provider_type] ?? [];

    return (
        <>
            <Head title="Vault Providers" />
            <SectionHeader
                title="Vault Providers"
                description="Connect an external secret store and reference its values as environment variables."
                action={
                    <Button onClick={openCreate} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        Add Vault Provider
                    </Button>
                }
            />

            <Toolbar
                action={
                    <div className="flex items-center gap-2">
                        <ToolbarMenu
                            icon={Filter}
                            title="Provider"
                            active={typeFilter !== 'All'}
                            label={typeFilter === 'All' ? 'All Providers' : getProviderLabel(typeFilter)}
                            value={typeFilter}
                            onChange={setTypeFilter}
                            options={[
                                { value: 'All', label: 'All Providers' },
                                ...VAULT_PROVIDERS.map((p) => ({ value: p.id, label: p.chip })),
                            ]}
                        />
                        <ViewToggle view={view} onChange={setView} />
                    </div>
                }
            >
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search Vault Providers" />
                <FilterMenu
                    title="Connection test"
                    value={testFilter}
                    onChange={setTestFilter}
                    options={TEST_OPTIONS}
                />
                {(search || typeFilter !== 'All' || testFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setTypeFilter('All');
                            setTestFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {providers.length === 0 ? (
                    <div className="flex flex-col items-center justify-center rounded-xl border bg-card p-12 text-center">
                        <KeyRound className="mb-4 size-10 text-muted-foreground/40" />
                        <h3 className="mb-2 text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No vault providers yet
                        </h3>
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground/70">
                            Connect HashiCorp Vault, Doppler, Infisical, or AWS Secrets Manager to inject secrets at
                            deploy time.
                        </p>
                        <Button onClick={openCreate} className="mt-4 h-9 gap-1.5 text-xs font-semibold">
                            <Plus className="size-3.5" />
                            Add Vault Provider
                        </Button>
                    </div>
                ) : filtered.length === 0 ? (
                    <div className="flex flex-col items-center justify-center gap-3 rounded-xl border bg-card p-12 text-center">
                        <Search className="size-10 text-muted-foreground/40" />
                        <h3 className="text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No matching vault providers found
                        </h3>
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground/70">
                            Try adjusting your search keywords or clearing the provider filter.
                        </p>
                        {hasFilters && (
                            <Button
                                variant="ghost"
                                onClick={() => {
                                    setSearch('');
                                    setTypeFilter('All');
                                }}
                                className="mt-2 text-xs font-semibold text-primary"
                            >
                                Clear All Filters
                            </Button>
                        )}
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((p) => {
                            const status = cardTestStatus[p.id] ?? savedStatusToTestStatus(p.last_test_status);
                            const isTesting = status === 'testing';
                            const copied = copiedId === p.id;
                            return (
                                <div
                                    key={p.id}
                                    className="group flex min-h-[124px] flex-col justify-between gap-3.5 rounded-lg border bg-card p-4 transition-colors hover:bg-accent/60"
                                >
                                    <div className="flex items-start justify-between gap-2.5">
                                        <div className="flex min-w-0 items-center gap-3">
                                            <div className="relative shrink-0">
                                                <span className="flex size-8 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                                    <KeyRound className="size-4" />
                                                </span>
                                                <span
                                                    aria-hidden
                                                    className={`absolute -right-0.5 -bottom-0.5 size-2.5 rounded-full border-2 border-background ${statusDotClass(status)}`}
                                                />
                                            </div>
                                            <div className="flex min-w-0 flex-col">
                                                <h3 className="truncate text-sm font-semibold text-foreground">
                                                    {p.name}
                                                </h3>
                                                <span className="mt-0.5 truncate font-mono text-xs text-muted-foreground">
                                                    {p.api_url || 'Provider default endpoint'}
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
                                                        aria-label={`Vault provider ${p.name} actions`}
                                                        className="size-7 rounded-md text-muted-foreground hover:bg-muted/80 hover:text-foreground focus-visible:ring-0"
                                                    >
                                                        <MoreHorizontal className="size-4" />
                                                    </Button>
                                                }
                                            />
                                            <DropdownMenuContent align="end" className="w-52">
                                                <DropdownMenuItem
                                                    disabled={isTesting}
                                                    onClick={() => testSavedProvider(p)}
                                                >
                                                    <TestConnectionIcon testing={isTesting} />
                                                    {testConnectionLabel(isTesting)}
                                                </DropdownMenuItem>
                                                <DropdownMenuItem onClick={() => handleCopySyntax(p)}>
                                                    {copied ? (
                                                        <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                                                    ) : (
                                                        <Copy className="size-3.5" />
                                                    )}
                                                    {copied ? 'Copied!' : 'Copy reference syntax'}
                                                </DropdownMenuItem>
                                                <DropdownMenuSeparator />
                                                <DropdownMenuItem onClick={() => openEdit(p)}>
                                                    <Pencil className="size-3.5" /> Edit provider
                                                </DropdownMenuItem>
                                                <DropdownMenuItem
                                                    variant="destructive"
                                                    onClick={() => setDeleteTarget(p)}
                                                >
                                                    <Trash2 className="size-3.5" /> Delete provider
                                                </DropdownMenuItem>
                                            </DropdownMenuContent>
                                        </DropdownMenu>
                                    </div>

                                    <div className="flex flex-col gap-2">
                                        <code className="truncate rounded-md bg-foreground/[0.04] px-2 py-1 font-mono text-[11px] text-primary">
                                            {vaultReferenceSyntax(p.name)}
                                        </code>
                                        <div className="flex flex-wrap items-center gap-1.5">
                                            <span className="rounded-md bg-foreground/[0.05] px-1.5 py-0.5 text-[10px] font-medium tracking-wide text-muted-foreground uppercase">
                                                {getProviderLabel(p.provider_type)}
                                            </span>
                                            {p.namespace && (
                                                <span className="rounded-md bg-foreground/[0.05] px-1.5 py-0.5 font-mono text-[10px] font-medium text-muted-foreground">
                                                    ns: {p.namespace}
                                                </span>
                                            )}
                                        </div>
                                    </div>
                                </div>
                            );
                        })}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="vault-providers"
                        head={
                            <>
                                <Th first>Name</Th>
                                <Th width={170} className="max-md:hidden">
                                    Provider
                                </Th>
                                <Th className="max-lg:hidden">Reference</Th>
                                <Th width={130}>Status</Th>
                                <Th align="right" width={160}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="provider" />}
                    >
                        {pagination.paged.map((p) => {
                            const status = cardTestStatus[p.id] ?? savedStatusToTestStatus(p.last_test_status);
                            return (
                                <Tr key={p.id} onClick={() => openEdit(p)}>
                                    <Td first>
                                        <CellTitle
                                            icon={
                                                <CellIcon>
                                                    <KeyRound className="size-4" />
                                                </CellIcon>
                                            }
                                            title={p.name}
                                            subtitle={p.api_url || 'Provider default endpoint'}
                                            mono
                                        />
                                    </Td>
                                    <Td className="max-md:hidden">
                                        <Chip>{getProviderLabel(p.provider_type)}</Chip>
                                    </Td>
                                    <Td mono muted className="max-lg:hidden">
                                        {vaultReferenceSyntax(p.name)}
                                    </Td>
                                    <Td>
                                        <TestBadge status={status} />
                                    </Td>
                                    <Td align="right">
                                        <RowActions>
                                            <RowAction
                                                label={testConnectionLabel(status === 'testing')}
                                                disabled={status === 'testing'}
                                                onClick={() => testSavedProvider(p)}
                                            >
                                                <TestConnectionIcon testing={status === 'testing'} />
                                            </RowAction>
                                            <RowAction
                                                label="Copy reference syntax"
                                                onClick={() => handleCopySyntax(p)}
                                            >
                                                {copiedId === p.id ? (
                                                    <Check className="size-3.5 text-success" />
                                                ) : (
                                                    <Copy className="size-3.5" />
                                                )}
                                            </RowAction>
                                            <RowAction label="Edit provider" onClick={() => openEdit(p)}>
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
                        <SheetTitle>{editing ? 'Edit Vault Provider' : 'Add Vault Provider'}</SheetTitle>
                        <SheetDescription>
                            Connect an external secret store and inject secrets into deployments.
                        </SheetDescription>
                    </SheetHeader>

                    <form
                        id="vault-provider-form"
                        onSubmit={submit}
                        autoComplete="off"
                        className="flex min-h-0 flex-1 flex-col"
                    >
                        <div className="flex-1 overflow-y-auto px-6 py-6">
                            <div className="flex flex-col gap-5">
                                <WizardField label="Provider Type" required>
                                    <Select
                                        value={data.provider_type}
                                        onValueChange={(v) => {
                                            const nextType = v ?? 'HASHICORP';
                                            setData((prev) => ({
                                                ...prev,
                                                provider_type: nextType,
                                                config_json: buildConfigJson(nextType, mount, extraFields),
                                            }));
                                        }}
                                    >
                                        <SelectTrigger className="h-9 w-full rounded-md bg-background">
                                            <SelectValue>
                                                {(() => {
                                                    const p = VAULT_PROVIDERS.find((v) => v.id === data.provider_type);
                                                    return (
                                                        <IconLabel
                                                            icon={
                                                                <BrandIcon
                                                                    brand={p?.brand ?? VAULT_PROVIDERS[0].brand}
                                                                />
                                                            }
                                                        >
                                                            {p?.label ?? data.provider_type}
                                                        </IconLabel>
                                                    );
                                                })()}
                                            </SelectValue>
                                        </SelectTrigger>
                                        <SelectContent className="bg-card">
                                            {VAULT_PROVIDERS.map((p) => (
                                                <SelectItem key={p.id} value={p.id}>
                                                    <IconLabel icon={<BrandIcon brand={p.brand} />}>
                                                        {p.label}
                                                    </IconLabel>
                                                </SelectItem>
                                            ))}
                                        </SelectContent>
                                    </Select>
                                </WizardField>

                                <WizardField label="Name" htmlFor="vault-name" required>
                                    <input
                                        id="vault-name"
                                        name="vault_name"
                                        type="text"
                                        autoComplete="off"
                                        value={data.name}
                                        onChange={(e) => setData('name', e.target.value)}
                                        placeholder="prod-vault"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground focus:border-ring focus:outline-none"
                                        required
                                        autoFocus
                                    />
                                </WizardField>

                                {data.provider_type === 'HASHICORP' && (
                                    <>
                                        <WizardField label="API URL" htmlFor="vault-url" required>
                                            <input
                                                id="vault-url"
                                                name="vault_api_url"
                                                type="url"
                                                autoComplete="off"
                                                value={data.api_url}
                                                onChange={(e) => setData('api_url', e.target.value)}
                                                placeholder="https://vault.example.com:8200"
                                                className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                            />
                                        </WizardField>

                                        <div className="grid grid-cols-2 gap-3">
                                            <WizardField label="KV Mount" htmlFor="vault-mount">
                                                <input
                                                    id="vault-mount"
                                                    type="text"
                                                    autoComplete="off"
                                                    value={mount}
                                                    onChange={(e) => {
                                                        const v = e.target.value;
                                                        setMount(v);
                                                        setData(
                                                            'config_json',
                                                            buildConfigJson('HASHICORP', v, extraFields),
                                                        );
                                                    }}
                                                    placeholder="secret"
                                                    className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                                />
                                            </WizardField>
                                            <WizardField label="Namespace" htmlFor="vault-ns" optional>
                                                <input
                                                    id="vault-ns"
                                                    type="text"
                                                    autoComplete="off"
                                                    value={data.namespace}
                                                    onChange={(e) => setData('namespace', e.target.value)}
                                                    placeholder="admin"
                                                    className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                                />
                                            </WizardField>
                                        </div>
                                    </>
                                )}

                                {dynamicDefs.map(([key, label, placeholder]) => (
                                    <WizardField key={key} label={label} htmlFor={`vault-field-${key}`}>
                                        <input
                                            id={`vault-field-${key}`}
                                            name={`vault_${key}`}
                                            type={isSecretField(key) ? 'password' : 'text'}
                                            autoComplete={isSecretField(key) ? 'new-password' : 'off'}
                                            value={extraFields[key] ?? ''}
                                            onChange={(e) => {
                                                const next = {
                                                    ...extraFields,
                                                    [key]: e.target.value,
                                                };
                                                setExtraFields(next);
                                                setData(
                                                    'config_json',
                                                    buildConfigJson(data.provider_type, mount, next),
                                                );
                                            }}
                                            placeholder={placeholder}
                                            className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                        />
                                    </WizardField>
                                ))}

                                <WizardField
                                    label={getTokenLabel(data.provider_type)}
                                    htmlFor="vault-token"
                                    optional={!!editing}
                                    hint={editing ? 'Leave blank to keep the existing encrypted token.' : undefined}
                                >
                                    <div className="relative flex w-full items-center">
                                        <input
                                            id="vault-token"
                                            name="vault_auth_token"
                                            type={showToken ? 'text' : 'password'}
                                            autoComplete="new-password"
                                            value={data.auth_token}
                                            onChange={(e) => setData('auth_token', e.target.value)}
                                            placeholder="Enter token / secret"
                                            className="h-9 w-full rounded-md border border-input bg-card pr-10 pl-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                        />
                                        <button
                                            type="button"
                                            aria-label={showToken ? 'Hide token' : 'Show token'}
                                            onClick={() => setShowToken((v) => !v)}
                                            className="absolute right-2 flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted/50 hover:text-foreground"
                                        >
                                            {showToken ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                                        </button>
                                    </div>
                                </WizardField>

                                <div className="rounded-lg bg-muted/30 p-2.5 text-[11px] text-muted-foreground">
                                    Reference format:{' '}
                                    <code className="font-mono font-semibold text-primary">
                                        {vaultReferenceSyntax(data.name)}
                                    </code>
                                </div>
                            </div>
                        </div>

                        <FormErrors errors={errors} />
                        <SheetFooter className="justify-between">
                            <TestConnectionButton
                                testing={formTestStatus === 'testing'}
                                result={formTestStatus}
                                onClick={testFormConnection}
                            />
                            <Button type="submit" form="vault-provider-form" disabled={processing || !data.name.trim()}>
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
                title="Delete Vault Provider"
                description={
                    deleteTarget
                        ? `Delete vault provider "${deleteTarget.name}"? Deployments referencing it will fail to resolve secrets.`
                        : ''
                }
                confirmLabel="Delete"
                onConfirm={confirmDelete}
            />
        </>
    );
}
