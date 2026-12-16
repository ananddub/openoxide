import { RowMenu } from '../components/ListKit';
import { Head, router, useHttp } from '@inertiajs/react';
import {
    CheckCircle2,
    ChevronDown,
    Copy,
    ExternalLink,
    Filter,
    GitBranch,
    KeyRound,
    Loader2,
    Plus,
    Search,
} from 'lucide-react';
import { type FormEvent, type ReactNode, useEffect, useMemo, useRef, useState } from 'react';
import { connectionTestFeedback } from '../lib/connectionTest';
import { copyText } from '../lib/clipboard';
import {
    TestConnectionButton,
    TestConnectionIcon,
    testConnectionLabel,
} from '../components/shared/TestConnectionButton';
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
    CardMenu,
    ViewToggle,
    useViewMode,
    FilterMenu,
    ClearFilters,
    TEST_OPTIONS,
    testOutcome,
} from '../components/ListKit';
import {
    BitbucketIcon,
    GiteaIcon,
    GithubIcon,
    GitlabIcon,
    GitProviderIcon,
} from '../components/icons/GitProviderIcons';
import { FormErrors } from '../components/shared/FormErrors';
import { Disclosure, SHEET_INPUT_CLS, SheetField, SwitchRow } from '../components/shared/SheetFields';
import { Button } from '../components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '../components/ui/dropdown';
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
    StatusBadge,
} from '../components/ui/table';
import { allOption } from '../components/shared/OptionIcons';

type GitProviderKind = 'github' | 'gitlab' | 'gitea' | 'bitbucket';

interface GitProviderItem {
    id: number;
    name: string;
    provider_type: GitProviderKind;
    url?: string | null;
    configured: boolean;
    last_test_status?: string | null;
    app_name?: string | null;
    app_id?: string | null;
    installation_id?: string | null;
    install_url?: string | null;
    client_id?: string | null;
    account_login?: string | null;
    account_avatar_url?: string | null;
    account_url?: string | null;
    account_type?: string | null;
    username?: string | null;
    workspace?: string | null;
    email?: string | null;
    internal_url?: string | null;
    group_name?: string | null;
    stored_secrets: string[];
    created_at?: string;
    updated_at?: string;
}

const INPUT_CLASS = `${SHEET_INPUT_CLS} font-mono`;

const canAuthorize = (p: GitProviderItem) =>
    (p.provider_type === 'gitlab' || p.provider_type === 'gitea') &&
    !!p.client_id &&
    p.stored_secrets.includes('client_secret');

const authorizeUrl = (p: GitProviderItem) => `/git-providers/${p.id}/oauth/authorize`;

function CopyField({ id, label, value }: { id: string; label: string; value: string }) {
    const [copied, setCopied] = useState(false);

    return (
        <SheetField label={label} htmlFor={id}>
            <div className="flex gap-2">
                <input id={id} readOnly value={value} onFocus={(e) => e.target.select()} className={INPUT_CLASS} />
                <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    title={copied ? 'Copied' : `Copy ${label}`}
                    onClick={() => {
                        void copyText(value).then((ok) => ok && setCopied(true));
                    }}
                    className="size-9 shrink-0"
                >
                    {copied ? <CheckCircle2 className="size-3.5" /> : <Copy className="size-3.5" />}
                </Button>
            </div>
        </SheetField>
    );
}

const KINDS: GitProviderKind[] = ['github', 'gitlab', 'gitea', 'bitbucket'];

const CREATE_MENU_ITEMS: {
    kind: GitProviderKind;
    name: string;
    description: string;
    icon: ReactNode;
}[] = [
    {
        kind: 'github',
        name: 'GitHub',
        description: 'Automatic App setup with webhooks',
        icon: <GithubIcon className="size-4" />,
    },
    {
        kind: 'gitlab',
        name: 'GitLab',
        description: 'OAuth application sign-in',
        icon: <GitlabIcon className="size-4" />,
    },
    {
        kind: 'bitbucket',
        name: 'Bitbucket',
        description: 'Username & API token',
        icon: <BitbucketIcon className="size-4" />,
    },
    {
        kind: 'gitea',
        name: 'Gitea / Forgejo',
        description: 'Self-hosted lightweight Git server',
        icon: <GiteaIcon className="size-4" />,
    },
];

const GIT_PROVIDER_LABELS: Record<GitProviderKind, string> = {
    github: 'GitHub App',
    gitlab: 'GitLab',
    gitea: 'Gitea',
    bitbucket: 'Bitbucket',
};

const KIND_NAMES: Record<GitProviderKind, string> = {
    github: 'GitHub',
    gitlab: 'GitLab',
    gitea: 'Gitea',
    bitbucket: 'Bitbucket',
};

const defaultUrl = (kind: GitProviderKind) => `https://${kind}.${kind === 'bitbucket' ? 'org' : 'com'}`;

// Bitbucket has no sign-in step, so saved credentials prove nothing until a test passes.
function connectionState(p: GitProviderItem): { ok: boolean; label: string } {
    if (!p.configured) return { ok: false, label: 'Action required' };
    if (p.last_test_status === 'failed') return { ok: false, label: 'Test failed' };
    if (p.provider_type === 'bitbucket' && p.last_test_status !== 'succeeded') {
        return { ok: false, label: 'Not verified' };
    }
    return { ok: true, label: 'Connected' };
}

function ProviderIcon({ p, className }: { p: GitProviderItem; className: string }) {
    if (p.account_avatar_url) {
        return (
            <img
                src={p.account_avatar_url}
                alt={p.account_login ?? p.name}
                className="size-full rounded-[inherit] object-cover"
            />
        );
    }
    return <GitProviderIcon kind={p.provider_type} className={className} />;
}

function AccountLink({ p }: { p: GitProviderItem }) {
    if (!p.account_login) return null;
    const label = `@${p.account_login}${p.account_type === 'Organization' ? ' · org' : ''}`;
    return p.account_url ? (
        <a href={p.account_url} target="_blank" rel="noreferrer" className="hover:text-foreground hover:underline">
            {label}
        </a>
    ) : (
        <span>{label}</span>
    );
}

function hostLine(p: GitProviderItem): string {
    return p.url || (p.app_name ? `App: ${p.app_name}` : p.workspace || 'Ready');
}

export default function GitProviders({
    providers,
    manifestState,
    oauthRedirectUri,
    webhookBaseUrl,
}: {
    providers: GitProviderItem[];
    sshKeys?: unknown[];
    manifestState: string;
    oauthRedirectUri: string;
    webhookBaseUrl: string;
}) {
    const [search, setSearch] = useState('');
    const [typeFilter, setTypeFilter] = useState('All');
    const [testFilter, setTestFilter] = useState('all');
    const [view, setView] = useViewMode('gitproviders', 'grid');
    const [manifestOpen, setManifestOpen] = useState(false);
    const [sheetOpen, setSheetOpen] = useState(false);
    const [kind, setKind] = useState<GitProviderKind>('github');
    const [editing, setEditing] = useState<GitProviderItem | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<GitProviderItem | null>(null);
    const [busy, setBusy] = useState(false);
    const [errors, setErrors] = useState<Partial<Record<string, string>>>({});
    const [testingId, setTestingId] = useState<number | null>(null);

    // GitHub manifest redirect fields
    const [ghBaseUrl, setGhBaseUrl] = useState('https://github.com');
    const [ghIsOrg, setGhIsOrg] = useState(false);
    const [ghOrgName, setGhOrgName] = useState('');

    // Edit / manual form fields
    const [name, setName] = useState('');
    const [url, setUrl] = useState('');
    const [fields, setFields] = useState<Record<string, string>>({});

    const testHttp = useHttp<Record<string, never>>({});

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return providers.filter((p) => {
            if (testFilter !== 'all' && testOutcome(p.last_test_status) !== testFilter) return false;
            if (typeFilter !== 'All' && p.provider_type !== typeFilter) return false;
            if (!q) return true;
            return [p.name, p.url, p.provider_type, p.app_name, p.username, p.workspace]
                .filter(Boolean)
                .join(' ')
                .toLowerCase()
                .includes(q);
        });
    }, [providers, search, typeFilter, testFilter]);

    const pagination = usePagination(filtered, 'git-providers');

    const openManual = (selectedKind: GitProviderKind) => {
        setEditing(null);
        setKind(selectedKind);
        setName('');
        setUrl('');
        setFields({});
        setErrors({});
        setSheetOpen(true);
    };

    const openManifest = () => {
        setGhBaseUrl('https://github.com');
        setGhIsOrg(false);
        setGhOrgName('');
        setSheetOpen(false);
        setManifestOpen(true);
    };

    const openCreate = (selectedKind: GitProviderKind) => {
        if (selectedKind === 'github') {
            openManifest();
            return;
        }
        openManual(selectedKind);
    };

    const openEdit = (p: GitProviderItem) => {
        setEditing(p);
        setErrors({});
        setKind(p.provider_type || 'github');
        setName(p.name);
        setUrl(p.url ?? '');
        setFields({
            app_name: p.app_name ?? '',
            app_id: p.app_id ?? '',
            installation_id: p.installation_id ?? '',
            client_id: p.client_id ?? '',
            username: p.username ?? '',
            workspace: p.workspace ?? '',
            email: p.email ?? '',
            internal_url: p.internal_url ?? '',
            group_name: p.group_name ?? '',
        });
        setSheetOpen(true);
    };

    const setField = (key: string, value: string) => setFields((prev) => ({ ...prev, [key]: value }));

    const submit = (e: FormEvent) => {
        e.preventDefault();
        if (editing && !name.trim()) return;
        setBusy(true);
        setErrors({});

        const publicUrl = url.trim() || defaultUrl(kind);
        // Only GitLab and Gitea can move; leaving the URL out of an update keeps it.
        const sendUrl = !editing || kind === 'gitlab' || kind === 'gitea';

        router.visit(editing ? `/git-providers/${editing.id}` : '/git-providers', {
            method: editing ? 'patch' : 'post',
            data: {
                name: name.trim(),
                provider_type: kind,
                ...(sendUrl && { url: publicUrl }),
                config_json: JSON.stringify(fields),
            },
            // `visit` remounts the page by default, closing the sheet before its errors can show.
            preserveState: true,
            preserveScroll: true,
            onFinish: () => setBusy(false),
            onError: setErrors,
            onSuccess: () => {
                setSheetOpen(false);
            },
        });
    };

    // GitHub's profile is only known after one successful call, so fetch it quietly once per provider.
    const profileHttp = useHttp<Record<string, never>>({});
    const profileTried = useRef(new Set<number>());
    useEffect(() => {
        const next = providers.find(
            (p) => p.provider_type === 'github' && p.configured && !p.account_login && !profileTried.current.has(p.id),
        );
        if (!next || profileHttp.processing) return;
        profileTried.current.add(next.id);
        void profileHttp.post(`/git-providers/${next.id}/test`, {
            onSuccess: () => router.reload({ only: ['providers'] }),
        });
    }, [providers, profileHttp]);

    const handleTest = (p: GitProviderItem) => {
        setTestingId(p.id);
        void testHttp.post(
            `/git-providers/${p.id}/test`,
            connectionTestFeedback({
                successMessage: `${p.name}: connection test passed`,
                failureMessage: 'Connection test failed.',
                fixedSuccessMessage: true,
                onResult: () => setTestingId(null),
                afterToast: () => router.reload({ only: ['providers'] }),
            }),
        );
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        router.delete(`/git-providers/${deleteTarget.id}`, {
            onFinish: () => setDeleteTarget(null),
        });
    };

    const hasFilters = search.trim().length > 0 || typeFilter !== 'All';

    // GitHub App manifest payload
    const cleanGhBase = ghBaseUrl.trim().replace(/\/$/, '') || 'https://github.com';
    const origin = typeof window !== 'undefined' ? window.location.origin : 'http://127.0.0.1:8000';
    const callbackUrl = `${origin}/git-providers/github/manifest/callback?gh=${encodeURIComponent(cleanGhBase)}`;
    // App names are unique across all of GitHub.
    const appName = `OpenOxide-${new Date().toISOString().slice(0, 10)}-${manifestState.slice(0, 6)}`;
    const manifestObj: Record<string, unknown> = {
        name: appName,
        url: origin,
        redirect_url: callbackUrl,
        setup_url: `${origin}/git-providers`,
        public: false,
        default_permissions: {
            contents: 'read',
            metadata: 'read',
            emails: 'read',
            pull_requests: 'write',
        },
    };
    // GitHub can only deliver to a public address, and refuses events without a webhook.
    if (/^https:\/\/(?!localhost\b|127\.|\[)/.test(webhookBaseUrl)) {
        manifestObj.hook_attributes = { url: `${webhookBaseUrl}/github` };
        manifestObj.default_events = ['push'];
    }
    const manifestJson = JSON.stringify(manifestObj);
    const githubOrg = ghIsOrg ? ghOrgName.trim() : '';
    const githubAppPath = githubOrg
        ? `/organizations/${encodeURIComponent(githubOrg)}/settings/apps/new`
        : '/settings/apps/new';
    const githubInstallationsUrl = `${cleanGhBase}${githubAppPath.replace('apps/new', 'installations')}`;
    const githubTargetAction = `${cleanGhBase}${githubAppPath}?state=${manifestState}`;

    // Saved secrets never reach the browser, so a blank one keeps its value.
    const stored = (key: string) => !!editing?.stored_secrets.includes(key);

    const renderField = (
        key: string,
        label: string,
        {
            type = 'text',
            placeholder = '',
            optional = false,
            required = false,
            description,
        }: {
            type?: 'text' | 'password' | 'email' | 'url';
            placeholder?: string;
            optional?: boolean;
            required?: boolean;
            description?: string;
        } = {},
    ) => (
        <SheetField key={key} label={label} htmlFor={`git-${key}`} optional={optional} hint={description}>
            <input
                id={`git-${key}`}
                name={`git_${key}`}
                type={type}
                autoComplete={type === 'password' ? 'new-password' : 'off'}
                value={key === 'url' ? url : (fields[key] ?? '')}
                placeholder={stored(key) ? 'Saved: blank keeps it' : placeholder}
                required={required && !stored(key)}
                onChange={(e) => (key === 'url' ? setUrl(e.target.value) : setField(key, e.target.value))}
                className={INPUT_CLASS}
            />
        </SheetField>
    );

    const isSet = (...keys: string[]) => keys.some((key) => stored(key) || !!(key === 'url' ? url : fields[key]));

    const pair = (...children: ReactNode[]) => <div className="flex flex-col gap-4">{children}</div>;

    const advanced = (keys: string[], ...children: ReactNode[]) => (
        <Disclosure key={editing?.id ?? 'new'} defaultOpen={!!editing && isSet(...keys)}>
            {children}
        </Disclosure>
    );

    const renderInternalUrl = (host: string, port: number) =>
        renderField('internal_url', 'Internal URL', {
            type: 'url',
            optional: true,
            placeholder: `http://${host.toLowerCase()}:${port}`,
            description: `Used when ${host} runs next to OpenOxide, e.g. a Docker service name.`,
        });

    const renderRedirectUri = () => <CopyField id="git-redirect-uri" label="Redirect URI" value={oauthRedirectUri} />;

    const renderGroupName = () =>
        renderField('group_name', 'Group Names', {
            optional: true,
            placeholder: 'my-org, other-group',
            description: 'Comma-separated group slugs for organization access.',
        });

    const renderProviderFields = (nameField: ReactNode) => {
        switch (kind) {
            case 'github':
                return (
                    <>
                        {pair(nameField, renderField('app_name', 'App Name'))}
                        <SheetField
                            label="GitHub URL"
                            htmlFor="git-url"
                            hint="Fixed when the app was created; its credentials belong to this instance."
                        >
                            <input id="git-url" readOnly value={url || defaultUrl(kind)} className={INPUT_CLASS} />
                        </SheetField>
                        {advanced(
                            ['installation_id', 'access_token'],
                            renderField('installation_id', 'Installation ID', {
                                optional: true,
                                description: 'Leave blank to find it from each repository.',
                            }),
                            renderField('access_token', 'Personal Access Token', {
                                type: 'password',
                                optional: true,
                                description: 'When set, used instead of the App to list and clone repositories.',
                            }),
                        )}
                    </>
                );
            case 'gitlab':
                return (
                    <>
                        {pair(
                            nameField,
                            renderField('url', 'GitLab URL', {
                                type: 'url',
                                placeholder: defaultUrl(kind),
                            }),
                        )}
                        {!editing && (
                            <>
                                {renderRedirectUri()}
                                {pair(
                                    renderField('client_id', 'Application ID', {
                                        required: true,
                                    }),
                                    renderField('client_secret', 'Application Secret', {
                                        type: 'password',
                                        required: true,
                                    }),
                                )}
                            </>
                        )}
                        {advanced(['internal_url', 'group_name'], renderInternalUrl('GitLab', 80), renderGroupName())}
                    </>
                );
            case 'gitea':
                return (
                    <>
                        {pair(
                            nameField,
                            renderField('url', 'Gitea URL', {
                                type: 'url',
                                placeholder: defaultUrl(kind),
                            }),
                        )}
                        {!editing && renderRedirectUri()}
                        {pair(
                            renderField('client_id', 'Client ID', { required: true }),
                            renderField('client_secret', 'Client Secret', {
                                type: 'password',
                                required: true,
                            }),
                        )}
                        {advanced(['internal_url'], renderInternalUrl('Gitea', 3000))}
                    </>
                );
            case 'bitbucket':
                return (
                    <>
                        {pair(nameField, renderField('username', 'Username', { required: true }))}
                        {pair(
                            renderField('email', 'Email', {
                                type: 'email',
                                optional: true,
                                description: 'Required for API tokens.',
                            }),
                            renderField('api_token', 'API Token', {
                                type: 'password',
                                required: !editing,
                                optional: !!editing,
                            }),
                        )}
                        {advanced(
                            ['workspace', 'app_password'],
                            renderField('workspace', 'Workspace', {
                                optional: true,
                                placeholder: 'For organization accounts',
                            }),
                            editing &&
                                renderField('app_password', 'App Password', {
                                    type: 'password',
                                    optional: true,
                                    description: 'Legacy; Atlassian is deprecating app passwords. Prefer an API token.',
                                }),
                        )}
                    </>
                );
        }
    };

    const submitLabel = editing
        ? kind === 'gitea'
            ? 'Save'
            : 'Update'
        : kind === 'bitbucket'
          ? 'Configure Bitbucket'
          : `Configure ${KIND_NAMES[kind]} App`;

    return (
        <>
            <Head title="Git Providers" />
            <SectionHeader
                title="Git Providers"
                description="Connect GitHub, GitLab, Bitbucket or Gitea once and every project reuses the authorization for repository deployments and webhooks."
                action={
                    <DropdownMenu>
                        <DropdownMenuTrigger
                            render={
                                <Button className="h-9 gap-1.5 px-3 text-sm font-medium">
                                    <Plus className="size-3.5" />
                                    New Provider
                                    <ChevronDown className="size-3.5 opacity-60" />
                                </Button>
                            }
                        />
                        <DropdownMenuContent align="end" className="min-w-[300px] p-1.5">
                            <div className="grid grid-cols-1 gap-1">
                                {CREATE_MENU_ITEMS.map((item) => (
                                    <DropdownMenuItem
                                        key={item.kind}
                                        onClick={() => openCreate(item.kind)}
                                        className="flex-col items-start gap-0.5 rounded-lg px-2.5 py-2"
                                    >
                                        <span className="flex items-center gap-2">
                                            {item.icon}
                                            <span className="text-[13px] font-medium text-foreground">{item.name}</span>
                                        </span>
                                        <span className="ps-6 text-[11px] leading-snug text-muted-foreground">
                                            {item.description}
                                        </span>
                                    </DropdownMenuItem>
                                ))}
                            </div>
                        </DropdownMenuContent>
                    </DropdownMenu>
                }
            />

            <Toolbar
                action={
                    <div className="flex items-center gap-2">
                        <FilterMenu
                            searchable={false}
                            title="Provider"
                            value={typeFilter}
                            onChange={setTypeFilter}
                            options={[
                                allOption('All', 'All Providers', Filter),
                                ...KINDS.map((k) => ({
                                    value: k as string,
                                    label: GIT_PROVIDER_LABELS[k],
                                    icon: <GitProviderIcon kind={k} className="size-4" />,
                                })),
                            ]}
                        />
                        <ViewToggle view={view} onChange={setView} />
                    </div>
                }
            >
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search by name, host or type…" />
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
                        <GitBranch className="mb-4 size-10 text-muted-foreground/40" />
                        <h3 className="mb-2 text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No Git providers yet
                        </h3>
                        <p className="mx-auto max-w-md text-sm leading-relaxed text-muted-foreground">
                            Connect GitHub, GitLab, Bitbucket or Gitea once and every project reuses the authorization
                            for repository deployments and webhooks.
                        </p>
                    </div>
                ) : filtered.length === 0 ? (
                    <div className="flex flex-col items-center justify-center gap-3 rounded-xl border bg-card p-12 text-center">
                        <Search className="size-10 text-muted-foreground/40" />
                        <h3 className="text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No providers match your search
                        </h3>
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground">
                            Try a different name, host or provider type.
                        </p>
                        {hasFilters && (
                            <Button
                                variant="ghost"
                                onClick={() => {
                                    setSearch('');
                                    setTypeFilter('All');
                                    setTestFilter('all');
                                }}
                                className="text-xs font-semibold text-primary"
                            >
                                Clear All Filters
                            </Button>
                        )}
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((p) => {
                            const testing = testingId === p.id;
                            return (
                                <ViewCard key={p.id}>
                                    <CardHeader
                                        icon={
                                            <div className="flex size-9 shrink-0 items-center justify-center overflow-hidden rounded-lg bg-foreground/[0.05] text-foreground">
                                                <ProviderIcon p={p} className="size-4.5" />
                                            </div>
                                        }
                                        title={p.name}
                                        subtitle={GIT_PROVIDER_LABELS[p.provider_type] || p.provider_type}
                                    >
                                        <CardMenu
                                            label={p.name}
                                            onEdit={() => openEdit(p)}
                                            onDelete={() => setDeleteTarget(p)}
                                        >
                                            {canAuthorize(p) && (
                                                <DropdownMenuItem
                                                    onClick={() => (window.location.href = authorizeUrl(p))}
                                                    className="gap-2 text-xs"
                                                >
                                                    <KeyRound className="size-3.5" /> Authorize / Connect
                                                </DropdownMenuItem>
                                            )}
                                            {p.install_url && (
                                                <DropdownMenuItem
                                                    onClick={() => window.open(p.install_url!, '_blank', 'noreferrer')}
                                                    className="gap-2 text-xs"
                                                >
                                                    <ExternalLink className="size-3.5" /> Install GitHub App
                                                </DropdownMenuItem>
                                            )}
                                            <DropdownMenuItem
                                                disabled={testing}
                                                onClick={() => handleTest(p)}
                                                className="gap-2 text-xs"
                                            >
                                                <TestConnectionIcon testing={testing} /> {testConnectionLabel(testing)}
                                            </DropdownMenuItem>
                                        </CardMenu>
                                    </CardHeader>
                                    <CardBody className="flex flex-col gap-0.5 truncate font-mono">
                                        <AccountLink p={p} />
                                        <span className="truncate">{hostLine(p)}</span>
                                    </CardBody>
                                    <CardFooter at={p.updated_at ?? p.created_at}>
                                        <span
                                            aria-hidden
                                            className={`size-1.5 shrink-0 rounded-full ${connectionState(p).ok ? 'bg-emerald-500' : 'bg-amber-500'}`}
                                        />
                                        <span className="truncate">{connectionState(p).label}</span>
                                    </CardFooter>
                                </ViewCard>
                            );
                        })}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="git-providers"
                        head={
                            <>
                                <Th first>Name</Th>
                                <Th width={160} className="max-md:hidden">
                                    Provider
                                </Th>
                                <Th width={170}>Status</Th>
                                <Th align="right" width={64}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="provider" />}
                    >
                        {pagination.paged.map((p) => {
                            const testing = testingId === p.id;
                            return (
                                <Tr key={p.id}>
                                    <Td first>
                                        <CellTitle
                                            icon={
                                                <CellIcon>
                                                    <ProviderIcon p={p} className="size-4" />
                                                </CellIcon>
                                            }
                                            title={p.name}
                                            subtitle={
                                                p.account_login ? `@${p.account_login} · ${hostLine(p)}` : hostLine(p)
                                            }
                                            mono
                                        />
                                    </Td>
                                    <Td className="max-md:hidden">
                                        <Chip>{GIT_PROVIDER_LABELS[p.provider_type] || p.provider_type}</Chip>
                                    </Td>
                                    <Td>
                                        <StatusBadge tone={connectionState(p).ok ? 'success' : 'warning'}>
                                            {connectionState(p).label}
                                        </StatusBadge>
                                    </Td>
                                    <Td align="right">
                                        <RowMenu
                                            label="Provider"
                                            onEdit={() => openEdit(p)}
                                            onDelete={() => setDeleteTarget(p)}
                                        >
                                            {canAuthorize(p) && (
                                                <DropdownMenuItem
                                                    onClick={() => window.location.assign(authorizeUrl(p))}
                                                    className="gap-2 text-xs"
                                                >
                                                    <KeyRound className="size-3.5" /> Authorize / Connect OAuth
                                                </DropdownMenuItem>
                                            )}
                                            {p.install_url && (
                                                <DropdownMenuItem
                                                    onClick={() => window.open(p.install_url!, '_blank', 'noreferrer')}
                                                    className="gap-2 text-xs"
                                                >
                                                    <ExternalLink className="size-3.5" /> Install GitHub App
                                                </DropdownMenuItem>
                                            )}
                                            <DropdownMenuItem
                                                disabled={testing}
                                                onClick={() => handleTest(p)}
                                                className="gap-2 text-xs"
                                            >
                                                <TestConnectionIcon testing={testing} /> {testConnectionLabel(testing)}
                                            </DropdownMenuItem>
                                        </RowMenu>
                                    </Td>
                                </Tr>
                            );
                        })}
                    </DataTable>
                )}
            </ListRegion>

            {/* GitHub App Manifest Redirect Sheet */}
            <Sheet open={manifestOpen} onOpenChange={setManifestOpen}>
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>New GitHub App</SheetTitle>
                        <SheetDescription>
                            GitHub will automatically configure the App manifest, permissions, and webhook callback in
                            OpenOxide.
                        </SheetDescription>
                    </SheetHeader>

                    <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                        <SheetField
                            label="GitHub URL"
                            htmlFor="gh-base-url"
                            hint="Leave as is for github.com. For GitHub Enterprise, use your instance URL."
                        >
                            <input
                                id="gh-base-url"
                                type="url"
                                autoComplete="off"
                                value={ghBaseUrl}
                                onChange={(e) => setGhBaseUrl(e.target.value)}
                                placeholder="https://github.com"
                                className={INPUT_CLASS}
                            />
                        </SheetField>
                        <SwitchRow
                            label="Organization"
                            hint="Create the app under an organization instead of your account."
                            checked={ghIsOrg}
                            onChange={setGhIsOrg}
                        />
                        {ghIsOrg && (
                            <SheetField label="Organization name" htmlFor="gh-org-name">
                                <input
                                    id="gh-org-name"
                                    autoComplete="off"
                                    value={ghOrgName}
                                    onChange={(e) => setGhOrgName(e.target.value)}
                                    placeholder="acme"
                                    className={INPUT_CLASS}
                                />
                            </SheetField>
                        )}
                        <a
                            href={githubInstallationsUrl}
                            target="_blank"
                            rel="noopener noreferrer"
                            className="w-fit text-xs text-muted-foreground hover:underline"
                        >
                            Unsure if you already have an app?
                        </a>
                    </div>

                    <SheetFooter>
                        <form action={githubTargetAction} method="post" className="w-full">
                            <input type="hidden" name="manifest" value={manifestJson} />
                            <Button
                                type="submit"
                                disabled={ghIsOrg && !githubOrg}
                                className="w-full cursor-pointer gap-2"
                            >
                                <GithubIcon className="size-4" /> Create GitHub App
                            </Button>
                        </form>
                    </SheetFooter>
                </SheetContent>
            </Sheet>

            {/* Edit / Manual Git Provider Sheet */}
            <Sheet
                open={sheetOpen}
                onOpenChange={setSheetOpen}
                onOpenChangeComplete={(open) => {
                    if (!open) {
                        setEditing(null);
                    }
                }}
            >
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle className="flex items-center gap-2.5">
                            <GitProviderIcon kind={kind} className="size-4.5" />
                            {editing ? `Update ${KIND_NAMES[kind]}` : `${KIND_NAMES[kind]} Provider`}
                        </SheetTitle>
                        <SheetDescription>
                            {!editing && kind !== 'bitbucket'
                                ? 'Create an OAuth app, save it here, then authorize it from the provider list.'
                                : !editing
                                  ? 'Connect with an Atlassian API token.'
                                  : 'Blank secret fields keep their saved value.'}
                        </SheetDescription>
                    </SheetHeader>

                    <form
                        id="git-provider-form"
                        onSubmit={submit}
                        autoComplete="off"
                        className="flex min-h-0 flex-1 flex-col"
                    >
                        <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                            {renderProviderFields(
                                <SheetField label="Name" htmlFor="git-name" optional={!editing}>
                                    <input
                                        id="git-name"
                                        name="git_provider_name"
                                        autoComplete="off"
                                        value={name}
                                        onChange={(e) => setName(e.target.value)}
                                        placeholder={editing ? 'Provider name' : 'Auto-set from profile'}
                                        className={INPUT_CLASS}
                                        required={!!editing}
                                        autoFocus
                                    />
                                </SheetField>,
                            )}
                        </div>

                        <FormErrors errors={errors} />

                        <SheetFooter className="justify-between">
                            <div className="flex items-center gap-2">
                                {editing && (
                                    <TestConnectionButton
                                        testing={testingId === editing.id}
                                        onClick={() => handleTest(editing)}
                                    />
                                )}
                                {editing && kind === 'gitea' && canAuthorize(editing) && (
                                    <Button
                                        type="button"
                                        variant="outline"
                                        onClick={() => window.location.assign(authorizeUrl(editing))}
                                    >
                                        Connect to Gitea
                                    </Button>
                                )}
                            </div>
                            <Button
                                type="submit"
                                form="git-provider-form"
                                disabled={busy || (!!editing && !name.trim())}
                            >
                                {busy ? (
                                    <>
                                        <Loader2 className="mr-2 size-4 animate-spin" />
                                        Saving…
                                    </>
                                ) : (
                                    submitLabel
                                )}
                            </Button>
                        </SheetFooter>
                    </form>
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                title="Delete Git provider"
                description={
                    deleteTarget
                        ? `Delete "${deleteTarget.name}"? A provider that services still use cannot be deleted. This cannot be undone.`
                        : ''
                }
                confirmLabel="Delete provider"
                onConfirm={confirmDelete}
            />
        </>
    );
}
