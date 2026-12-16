import { RowMenu } from '../components/ListKit';
import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { Check, Copy, KeyRound, Loader2, MoreVertical, Pencil, Plus, Search, Filter, Trash2 } from 'lucide-react';
import { type FormEvent, useMemo, useState } from 'react';
import phaseLogo from '../assets/brands/phase.svg';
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
import { Advanced, Field, FieldRow, INPUT_CLS, SecretInput } from '../components/shared/FormKit';
import { cn } from '../lib/utils';
import { FormErrors } from '../components/shared/FormErrors';
import { Button } from '../components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../components/ui/dropdown';
import { type Brand, BrandIcon } from '../components/shared/BrandIcon';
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
import { allOption } from '../components/shared/OptionIcons';

interface VaultProvider {
    id: number;
    name: string;
    provider_type: string;
    api_url?: string | null;
    namespace?: string | null;
    config_json?: string | null;
    last_test_status?: string | null;
    last_tested_at?: string | null;
    created_at?: string;
    updated_at?: string;
}

const VAULT_PROVIDERS = [
    {
        id: 'HASHICORP',
        label: 'HashiCorp Vault / OpenBao',
        chip: 'HashiCorp Vault',
        token: 'Vault Token',
        reference: '<path>:<field>',
        brand: {
            src: 'https://thesvg.org/icons/vault/mono.svg',
            mono: true,
            fallback: KeyRound,
        },
    },
    {
        id: 'DOPPLER',
        label: 'Doppler',
        chip: 'Doppler',
        token: 'Service Token',
        reference: '<KEY>',
        brand: { slug: 'doppler', fallback: KeyRound },
    },
    {
        id: 'INFISICAL',
        label: 'Infisical',
        chip: 'Infisical',
        token: 'Client Secret',
        reference: '<KEY>',
        brand: { slug: 'infisical', dark: true, fallback: KeyRound },
    },
    {
        id: 'AWS',
        label: 'AWS Secrets Manager',
        chip: 'AWS Secrets Manager',
        token: 'Secret Access Key',
        reference: '<secret>:<field>',
        brand: { slug: 'aws-aws-secrets-manager', fallback: KeyRound },
    },
    {
        id: 'AWS_PARAMETER_STORE',
        label: 'AWS Parameter Store',
        chip: 'AWS Parameter Store',
        token: 'Secret Access Key',
        reference: '</path/name>',
        brand: {
            slug: 'aws-res-aws-systems-manager-parameter-store',
            fallback: KeyRound,
        },
    },
    {
        id: 'AZURE',
        label: 'Azure Key Vault',
        chip: 'Azure Key Vault',
        token: 'Client Secret',
        reference: '<secret-name>',
        brand: { slug: 'azure-key-vaults', fallback: KeyRound },
    },
    {
        id: 'SCALEWAY',
        label: 'Scaleway Secret Manager',
        chip: 'Scaleway Secret Manager',
        token: 'Secret Key',
        reference: '<folder>/<name>:<field>',
        brand: { slug: 'scaleway', mono: true, fallback: KeyRound },
    },
    {
        id: 'PHASE',
        label: 'Phase',
        chip: 'Phase',
        token: 'Service Token',
        reference: '<KEY>',
        brand: { src: phaseLogo, mono: true, fallback: KeyRound },
    },
] satisfies {
    id: string;
    label: string;
    chip: string;
    token: string;
    reference: string;
    brand: Brand;
}[];

const VAULT_FIELD_DEFINITIONS: Record<string, Array<[string, string, string]>> = {
    INFISICAL: [
        ['siteUrl', 'Site URL', 'https://app.infisical.com'],
        ['clientId', 'Client ID', 'Universal Auth client ID'],
        ['projectId', 'Project ID', 'Infisical project ID'],
        ['environmentSlug', 'Environment', 'prod'],
        ['secretPath', 'Secret Path', '/'],
    ],
    AWS: [
        ['region', 'Region', 'us-east-1'],
        ['accessKeyId', 'Access Key ID', 'AKIA...'],
        ['endpoint', 'Endpoint (optional)', 'https://...'],
    ],
    AWS_PARAMETER_STORE: [
        ['region', 'Region', 'us-east-1'],
        ['accessKeyId', 'Access Key ID', 'AKIA...'],
        ['parameterPath', 'Path Prefix (optional)', '/myapp, prepended to names without a leading /'],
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
    ],
    SCALEWAY: [
        ['region', 'Region', 'fr-par'],
        ['projectId', 'Project ID', 'Scaleway project ID'],
        ['apiUrl', 'API URL (optional)', 'https://api.scaleway.com'],
    ],
    PHASE: [
        ['appId', 'App ID', 'Phase app ID'],
        ['env', 'Environment', 'production'],
        ['path', 'Path (optional)', '/'],
        ['apiUrl', 'API URL (optional)', 'https://api.phase.dev'],
    ],
};

function getProviderLabel(type: string): string {
    const found = VAULT_PROVIDERS.find((p) => p.id === type.toUpperCase());
    return found?.chip ?? type;
}

function getProviderEndpoint(provider: VaultProvider): string {
    let config: Record<string, string> = {};
    try {
        config = JSON.parse(provider.config_json || '{}');
    } catch {
        config = {};
    }
    const endpoint =
        provider.provider_type === 'HASHICORP'
            ? provider.api_url
            : config.siteUrl || config.vaultUri || config.apiUrl || config.endpoint || config.region;
    return endpoint || 'Provider default endpoint';
}

function getProvider(type: string) {
    return VAULT_PROVIDERS.find((p) => p.id === type.toUpperCase()) ?? VAULT_PROVIDERS[0];
}

function vaultReferenceSyntax(name: string, type: string): string {
    return `\${{vault.${name || '<name>'}.${getProvider(type).reference}}}`;
}

export default function Vault({
    providers,
    usage,
}: {
    providers: VaultProvider[];
    /** Environments and services that reference each provider, by provider id. */
    usage: Record<number, string[]>;
}) {
    const [search, setSearch] = useState('');
    const [typeFilter, setTypeFilter] = useState('All');
    const [testFilter, setTestFilter] = useState('all');
    const [view, setView] = useViewMode('vault', 'grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<VaultProvider | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<VaultProvider | null>(null);
    const [copiedId, setCopiedId] = useState<number | null>(null);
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
        id: number | null;
        provider_type: string;
        api_url: string;
        auth_token: string;
        namespace: string;
        config_json: string;
    }>({
        id: null,
        provider_type: 'HASHICORP',
        api_url: '',
        auth_token: '',
        namespace: '',
        config_json: '{}',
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
        setFormTestStatus(undefined);
        setSheetOpen(true);
    };

    const handleCopySyntax = async (p: VaultProvider) => {
        if (!(await copyText(vaultReferenceSyntax(p.name, p.provider_type)))) return;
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
                    setSheetOpen(false);
                },
            });
        } else {
            post('/vault-providers', {
                onSuccess: () => {
                    setSheetOpen(false);
                },
            });
        }
    };

    const testFormConnection = () => {
        setFormTestStatus('testing');
        testHttp.setData({
            id: editing?.id ?? null,
            provider_type: data.provider_type,
            api_url: data.api_url,
            auth_token: data.auth_token,
            namespace: data.namespace,
            config_json: buildConfigJson(data.provider_type, mount, extraFields),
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
                onResult: ({ ok }) =>
                    setCardTestStatus((prev) => ({
                        ...prev,
                        [p.id]: ok ? 'success' : 'failed',
                    })),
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
    const optionalDefs = dynamicDefs.filter(([, label]) => label.includes('(optional)'));
    const requiredDefs = dynamicDefs.filter(([, label]) => !label.includes('(optional)'));

    const renderConfigField = ([key, label, placeholder]: [string, string, string]) => (
        <Field key={key} label={label.replace(' (optional)', '')}>
            <input
                name={`vault_${key}`}
                autoComplete="off"
                value={extraFields[key] ?? ''}
                onChange={(e) => {
                    const next = { ...extraFields, [key]: e.target.value };
                    setExtraFields(next);
                    setData('config_json', buildConfigJson(data.provider_type, mount, next));
                }}
                placeholder={placeholder}
                className={cn(INPUT_CLS, 'font-mono')}
            />
        </Field>
    );

    return (
        <>
            <Head title="Vault Providers" />
            <SectionHeader
                title="Vault Providers"
                description="Connect an external secret store and reference its values as environment variables."
                action={
                    <Button onClick={openCreate} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        New Vault Provider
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
                            value={typeFilter}
                            onChange={setTypeFilter}
                            options={[
                                allOption('All', 'All Providers', Filter),
                                ...VAULT_PROVIDERS.map((p) => ({
                                    value: p.id,
                                    label: p.chip,
                                    icon: <BrandIcon brand={p.brand} />,
                                })),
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
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground">
                            Connect HashiCorp Vault, Doppler, Infisical, AWS, Azure, Scaleway, or Phase to inject
                            secrets at deploy time.
                        </p>
                        <Button onClick={openCreate} className="mt-4 h-9 gap-1.5 text-xs font-semibold">
                            <Plus className="size-3.5" />
                            New Vault Provider
                        </Button>
                    </div>
                ) : filtered.length === 0 ? (
                    <div className="flex flex-col items-center justify-center gap-3 rounded-xl border bg-card p-12 text-center">
                        <Search className="size-10 text-muted-foreground/40" />
                        <h3 className="text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No matching vault providers found
                        </h3>
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground">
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
                                <ViewCard key={p.id}>
                                    <CardHeader
                                        icon={
                                            <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                                <BrandIcon
                                                    brand={getProvider(p.provider_type).brand}
                                                    className="size-5"
                                                />
                                            </span>
                                        }
                                        title={p.name}
                                        subtitle={<span className="font-mono">{getProviderEndpoint(p)}</span>}
                                    >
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
                                                        <MoreVertical className="size-4" />
                                                    </Button>
                                                }
                                            />
                                            <DropdownMenuContent align="end" className="w-52">
                                                <DropdownMenuItem onClick={() => openEdit(p)}>
                                                    <Pencil className="size-3.5" /> Edit provider
                                                </DropdownMenuItem>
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
                                                <DropdownMenuItem
                                                    variant="destructive"
                                                    onClick={() => setDeleteTarget(p)}
                                                >
                                                    <Trash2 className="size-3.5" /> Delete provider
                                                </DropdownMenuItem>
                                            </DropdownMenuContent>
                                        </DropdownMenu>
                                    </CardHeader>
                                    <CardBody>
                                        <code className="block truncate rounded-md bg-foreground/[0.04] px-2 py-1 font-mono text-[11px] text-primary">
                                            {vaultReferenceSyntax(p.name, p.provider_type)}
                                        </code>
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
                        storageKey="vault-providers"
                        head={
                            <>
                                <Th first>Name</Th>
                                <Th width={170} className="max-md:hidden">
                                    Provider
                                </Th>
                                <Th className="max-lg:hidden">Reference</Th>
                                <Th width={130}>Status</Th>
                                <Th align="right" width={64}>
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
                                                    <BrandIcon brand={getProvider(p.provider_type).brand} />
                                                </CellIcon>
                                            }
                                            title={p.name}
                                            subtitle={getProviderEndpoint(p)}
                                            mono
                                        />
                                    </Td>
                                    <Td className="max-md:hidden">
                                        <Chip>{getProviderLabel(p.provider_type)}</Chip>
                                    </Td>
                                    <Td mono muted className="max-lg:hidden">
                                        {vaultReferenceSyntax(p.name, p.provider_type)}
                                    </Td>
                                    <Td>
                                        <TestBadge status={status} />
                                    </Td>
                                    <Td align="right">
                                        <RowMenu
                                            label="Provider"
                                            onEdit={() => openEdit(p)}
                                            onDelete={() => setDeleteTarget(p)}
                                        >
                                            <DropdownMenuItem
                                                disabled={status === 'testing'}
                                                onClick={() => testSavedProvider(p)}
                                                className="gap-2 text-xs"
                                            >
                                                <TestConnectionIcon testing={status === 'testing'} />{' '}
                                                {testConnectionLabel(status === 'testing')}
                                            </DropdownMenuItem>
                                            <DropdownMenuItem
                                                onClick={() => handleCopySyntax(p)}
                                                className="gap-2 text-xs"
                                            >
                                                {copiedId === p.id ? (
                                                    <Check className="size-3.5 text-success" />
                                                ) : (
                                                    <Copy className="size-3.5" />
                                                )}{' '}
                                                Copy reference syntax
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
                        <SheetTitle>{editing ? 'Edit Vault Provider' : 'New Vault Provider'}</SheetTitle>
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
                        <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                            <FieldRow>
                                <Field
                                    label="Provider Type"
                                    hint={editing ? 'The type cannot be changed after creation.' : undefined}
                                >
                                    <SearchSelect
                                        disabled={!!editing}
                                        aria-label="Provider Type"
                                        searchPlaceholder="Search providers…"
                                        value={data.provider_type}
                                        onValueChange={(nextType) => {
                                            setExtraFields({});
                                            setFormTestStatus(undefined);
                                            setData((prev) => ({
                                                ...prev,
                                                provider_type: nextType,
                                                auth_token: '',
                                                config_json: buildConfigJson(nextType, mount, {}),
                                            }));
                                        }}
                                        searchable
                                        options={VAULT_PROVIDERS.map((p) => ({
                                            value: p.id,
                                            label: p.label,
                                            icon: <BrandIcon brand={p.brand} />,
                                        }))}
                                    />
                                </Field>
                                <Field label="Name">
                                    <input
                                        name="vault_name"
                                        autoComplete="off"
                                        value={data.name}
                                        onChange={(e) => setData('name', e.target.value)}
                                        placeholder="prod-vault"
                                        title="Letters, numbers, hyphens and underscores"
                                        className={INPUT_CLS}
                                        required
                                        autoFocus
                                    />
                                </Field>
                            </FieldRow>

                            {editing && usage[editing.id] && (
                                <p className="rounded-md bg-muted/30 p-2.5 text-[11px] text-muted-foreground">
                                    Referenced by {usage[editing.id].join(', ')}. Remove those references before
                                    renaming this provider.
                                </p>
                            )}

                            {data.provider_type === 'HASHICORP' && (
                                <>
                                    <Field label="API URL">
                                        <input
                                            name="vault_api_url"
                                            type="url"
                                            autoComplete="off"
                                            value={data.api_url}
                                            onChange={(e) => setData('api_url', e.target.value)}
                                            placeholder="https://vault.example.com:8200"
                                            className={cn(INPUT_CLS, 'font-mono')}
                                        />
                                    </Field>
                                    <FieldRow>
                                        <Field label="KV Mount">
                                            <input
                                                autoComplete="off"
                                                value={mount}
                                                onChange={(e) => {
                                                    setMount(e.target.value);
                                                    setData(
                                                        'config_json',
                                                        buildConfigJson('HASHICORP', e.target.value, extraFields),
                                                    );
                                                }}
                                                placeholder="secret"
                                                className={cn(INPUT_CLS, 'font-mono')}
                                            />
                                        </Field>
                                        <Field label="Namespace" optional>
                                            <input
                                                autoComplete="off"
                                                value={data.namespace}
                                                onChange={(e) => setData('namespace', e.target.value)}
                                                placeholder="admin"
                                                className={cn(INPUT_CLS, 'font-mono')}
                                            />
                                        </Field>
                                    </FieldRow>
                                </>
                            )}

                            <Field
                                label={getProvider(data.provider_type).token}
                                optional={!!editing}
                                hint={editing ? 'Leave blank to keep the existing encrypted token.' : undefined}
                            >
                                <SecretInput
                                    name="vault_auth_token"
                                    label="token"
                                    value={data.auth_token}
                                    onChange={(value) => setData('auth_token', value)}
                                    placeholder="Enter token / secret"
                                />
                            </Field>

                            {requiredDefs.length > 0 && <FieldRow>{requiredDefs.map(renderConfigField)}</FieldRow>}

                            {optionalDefs.length > 0 && (
                                <Advanced
                                    key={editing?.id ?? 'new'}
                                    defaultOpen={optionalDefs.some(([key]) => !!extraFields[key])}
                                >
                                    <FieldRow>{optionalDefs.map(renderConfigField)}</FieldRow>
                                </Advanced>
                            )}

                            <div className="rounded-md bg-muted/30 p-2.5 text-[11px] text-muted-foreground">
                                Reference format:{' '}
                                <code className="font-mono font-semibold text-primary">
                                    {vaultReferenceSyntax(data.name, data.provider_type)}
                                </code>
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
                        ? usage[deleteTarget.id]
                            ? `"${deleteTarget.name}" is referenced by ${usage[deleteTarget.id].join(', ')}. Remove those references before deleting it.`
                            : `Delete vault provider "${deleteTarget.name}"? No variables reference it.`
                        : ''
                }
                confirmLabel="Delete"
                onConfirm={confirmDelete}
            />
        </>
    );
}
