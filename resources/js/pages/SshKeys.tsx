import { RowMenu } from '../components/ListKit';
import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { Check, Copy, Download, Eye, EyeOff, Filter, Loader2, Plus, RefreshCw, Sparkles, Terminal } from 'lucide-react';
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
    CardMenu,
    ViewToggle,
    useViewMode,
    ClearFilters,
} from '../components/ListKit';
import { DropdownMenuItem } from '../components/ui/dropdown';
import { Button } from '../components/ui/button';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { copyText } from '../lib/clipboard';
import { DataTable, PaginationFooter, Th, Tr, Td, usePagination, CellTitle } from '../components/ui/table';
import { type SearchSelectOption } from '../components/ui/search-select';
import { SshKeyIcon } from '../components/shared/ResourceIcons';

interface SshKeyDetails {
    id: number;
    name: string;
    public_key: string;
    private_key: string;
    fingerprint?: string | null;
}

interface SshKey {
    id: number;
    name: string;
    public_key: string;
    fingerprint?: string | null;
    created_at: string;
    updated_at?: string;
}

type TypeFilter = 'All' | 'ED25519' | 'RSA';

function getKeyType(pubKey: string): string {
    const trimmed = pubKey.trim();
    if (trimmed.startsWith('ssh-ed25519')) return 'ED25519';
    if (trimmed.startsWith('ssh-rsa')) return 'RSA';
    if (trimmed.startsWith('ecdsa-')) return 'ECDSA';
    return 'KEY';
}

const KEY_TYPE_DOT_COLORS: Record<string, string> = {
    RSA: 'bg-emerald-500',
    ED25519: 'bg-sky-500',
    ECDSA: 'bg-amber-500',
};

function KeyTypeDot({ keyType }: { keyType: string }) {
    const dotColor = KEY_TYPE_DOT_COLORS[keyType] ?? 'bg-zinc-400 dark:bg-zinc-500';
    return <span className={`size-1.5 rounded-full ${dotColor}`} aria-hidden="true" />;
}

const TYPE_FILTERS: ReadonlyArray<SearchSelectOption & { value: TypeFilter }> = [
    { value: 'All', label: 'All Types' },
    { value: 'ED25519', label: 'Ed25519', icon: <KeyTypeDot keyType="ED25519" /> },
    { value: 'RSA', label: 'RSA', icon: <KeyTypeDot keyType="RSA" /> },
];

function KeyTypeBadge({ pubKey }: { pubKey: string }) {
    const keyType = getKeyType(pubKey);

    return (
        <span className="inline-flex shrink-0 items-center gap-1.5 font-mono text-[11px] text-foreground/80">
            <KeyTypeDot keyType={keyType} />
            {keyType}
        </span>
    );
}

const KEY_TYPE_LABELS: Record<string, string> = {
    ED25519: 'Ed25519',
    RSA: 'RSA',
    ECDSA: 'ECDSA',
};

function keyTypeLabel(pubKey: string): string {
    const type = getKeyType(pubKey);
    return KEY_TYPE_LABELS[type] ?? 'SSH key';
}

function PublicKeyPreview({ pubKey }: { pubKey: string }) {
    const trimmed = pubKey.trim();
    if (!trimmed) return <span className="truncate">Private key only</span>;

    const [algorithm] = trimmed.split(/\s+/, 1);
    return (
        <div className="flex min-w-0 items-center gap-2 overflow-hidden" title={trimmed}>
            <span className="shrink-0 text-emerald-700 dark:text-emerald-400">{algorithm}</span>
            <span className="min-w-0 truncate">{trimmed.slice(algorithm.length).trimStart()}</span>
        </div>
    );
}

function HighlightedPublicKey({ pubKey }: { pubKey: string }) {
    const parts = pubKey.trim().split(/\s+/);
    const algo = parts[0] ?? '';
    const body = parts[1] ?? '';
    const comment = parts.slice(2).join(' ');
    return (
        <>
            <span className="text-[#ff7b72]">{algo}</span>
            {body && <span className="text-[#a5d6ff]"> {body}</span>}
            {comment && <span className="text-[#8b949e]"> {comment}</span>}
        </>
    );
}

function HighlightedAuthorizeCmd({ pubKey }: { pubKey: string }) {
    const trimmed = pubKey.trim();
    return (
        <>
            <span className="text-[#79c0ff]">mkdir</span> <span className="text-[#ffa657]">-p</span>{' '}
            <span className="text-[#e6edf3]">~/.ssh</span> <span className="text-[#ff7b72]">&amp;&amp;</span>{' '}
            <span className="text-[#79c0ff]">chmod</span> <span className="text-[#ffa657]">700</span>{' '}
            <span className="text-[#e6edf3]">~/.ssh</span> <span className="text-[#ff7b72]">&amp;&amp;</span>{' '}
            <span className="text-[#79c0ff]">echo</span> <span className="text-[#a5d6ff]">&quot;{trimmed}&quot;</span>{' '}
            <span className="text-[#ff7b72]">&gt;&gt;</span>{' '}
            <span className="text-[#e6edf3]">~/.ssh/authorized_keys</span>{' '}
            <span className="text-[#ff7b72]">&amp;&amp;</span> <span className="text-[#79c0ff]">chmod</span>{' '}
            <span className="text-[#ffa657]">600</span> <span className="text-[#e6edf3]">~/.ssh/authorized_keys</span>
        </>
    );
}

export default function SshKeys({ keys }: { keys: SshKey[] }) {
    const [search, setSearch] = useState('');
    const [typeFilter, setTypeFilter] = useState<TypeFilter>('All');
    const [view, setView] = useViewMode('sshkeys', 'grid');
    const [createOpen, setCreateOpen] = useState(false);
    const [viewTarget, setViewTarget] = useState<SshKey | null>(null);
    const [editTarget, setEditTarget] = useState<SshKey | null>(null);
    const editForm = useForm({ name: '', public_key: '', private_key: '' });
    const detailsHttp = useHttp<Record<string, never>, SshKeyDetails>({});
    const [details, setDetails] = useState<SshKeyDetails | null>(null);
    const [detailsLoading, setDetailsLoading] = useState(false);
    const [revealPrivate, setRevealPrivate] = useState(false);
    const [copiedPrivate, setCopiedPrivate] = useState(false);
    const [deleteTarget, setDeleteTarget] = useState<SshKey | null>(null);
    const [copiedId, setCopiedId] = useState<number | null>(null);
    const [copiedAuth, setCopiedAuth] = useState(false);

    const generateHttp = useHttp<{ key_type: 'ed25519' | 'rsa' }, { private_key: string; public_key: string }>({
        key_type: 'ed25519',
    });
    const generating = generateHttp.processing;

    const { data, setData, post, processing, reset, errors } = useForm({
        name: '',
        generate: false,
        public_key: '',
        private_key: '',
    });

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return keys.filter(
            (k) =>
                (typeFilter === 'All' || getKeyType(k.public_key) === typeFilter) &&
                (k.name.toLowerCase().includes(q) || k.public_key.toLowerCase().includes(q)),
        );
    }, [keys, search, typeFilter]);

    const pagination = usePagination(filtered, 'ssh-keys');

    const handleGeneratePair = (keyType: 'ed25519' | 'rsa') => {
        generateHttp.transform(() => ({ key_type: keyType }));
        void generateHttp.post('/ssh-keys/generate', {
            onSuccess: (pair) => {
                setData((prev) => ({
                    ...prev,
                    private_key: pair.private_key,
                    public_key: pair.public_key,
                    name: prev.name || `Auto-${keyType.toUpperCase()}-${Date.now().toString().slice(-4)}`,
                }));
                toast.success(`Generated ${keyType.toUpperCase()} key pair — press Save when ready.`);
            },
            onError: () => {
                toast.error('Failed to generate SSH key pair');
            },
        });
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        post('/ssh-keys', {
            onSuccess: () => {
                reset();
                setCreateOpen(false);
            },
        });
    };

    const copyKey = async (key: SshKey) => {
        if (!(await copyText(key.public_key))) return;
        setCopiedId(key.id);
        toast.success(`"${key.name}" copied!`);
        setTimeout(() => setCopiedId(null), 1500);
    };

    const authorizeCommand = data.public_key.trim()
        ? `mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo "${data.public_key.trim()}" >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys`
        : '';

    const copyAuthorizeCommand = async () => {
        if (!authorizeCommand || !(await copyText(authorizeCommand))) return;
        setCopiedAuth(true);
        setTimeout(() => setCopiedAuth(false), 1500);
    };

    const loadDetails = (key: SshKey, onLoaded?: (loaded: SshKeyDetails) => void) => {
        setDetails(null);
        setRevealPrivate(false);
        setDetailsLoading(true);
        void detailsHttp.get(`/ssh-keys/${key.id}`, {
            onSuccess: (response: unknown) => {
                const loaded = response as SshKeyDetails;
                setDetails(loaded);
                onLoaded?.(loaded);
            },
            onError: () => toast.error('Failed to load SSH key'),
            onFinish: () => setDetailsLoading(false),
        });
    };

    const openView = (key: SshKey | null) => {
        setViewTarget(key);
        if (key) loadDetails(key);
        else setDetails(null);
    };

    const openEdit = (key: SshKey | null) => {
        setEditTarget(key);
        setRevealPrivate(false);
        editForm.setData({ name: key?.name ?? '', public_key: key?.public_key ?? '', private_key: '' });
        editForm.clearErrors();
        if (key) {
            loadDetails(key, (loaded) =>
                editForm.setData({
                    name: loaded.name,
                    public_key: loaded.public_key,
                    private_key: loaded.private_key,
                }),
            );
        } else {
            setDetails(null);
        }
    };

    const copyPrivateKey = async () => {
        if (!details?.private_key || !(await copyText(details.private_key))) return;
        setCopiedPrivate(true);
        toast.success('Private key copied!');
        setTimeout(() => setCopiedPrivate(false), 1500);
    };

    const submitEdit = (e: FormEvent) => {
        e.preventDefault();
        if (!editTarget) return;
        editForm.patch(`/ssh-keys/${editTarget.id}`, {
            onSuccess: () => openEdit(null),
        });
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        router.delete(`/ssh-keys/${deleteTarget.id}`, {
            onFinish: () => setDeleteTarget(null),
        });
    };

    return (
        <>
            <Head title="SSH Keys" />
            <SectionHeader
                title="SSH Keys"
                description="Encrypted Ed25519 and RSA keys used to authenticate with your remote servers."
                action={
                    <Button onClick={() => setCreateOpen(true)} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        New SSH Key
                    </Button>
                }
            />

            <Toolbar
                action={
                    <div className="flex items-center gap-2">
                        <ToolbarMenu
                            icon={Filter}
                            title="Key type"
                            active={typeFilter !== 'All'}
                            value={typeFilter}
                            onChange={setTypeFilter}
                            options={TYPE_FILTERS}
                        />
                        <ViewToggle view={view} onChange={setView} />
                    </div>
                }
            >
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search SSH keys..." />
                {(search || typeFilter !== 'All') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setTypeFilter('All');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-border p-12 text-center text-sm text-muted-foreground">
                        {keys.length === 0
                            ? 'No SSH keys yet. Click "New SSH Key" to generate one.'
                            : 'No SSH keys match your search or filter.'}
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((key) => (
                            <ViewCard key={key.id}>
                                <CardHeader
                                    icon={<SshKeyIcon id={key.id} />}
                                    title={key.name}
                                    subtitle={`${keyTypeLabel(key.public_key)} key pair`}
                                >
                                    <CardMenu
                                        label={key.name}
                                        onEdit={() => openEdit(key)}
                                        onDelete={() => setDeleteTarget(key)}
                                    >
                                        <DropdownMenuItem onClick={() => openView(key)} className="gap-2 text-xs">
                                            <Eye className="size-3.5" /> View
                                        </DropdownMenuItem>
                                        <DropdownMenuItem onClick={() => copyKey(key)} className="gap-2 text-xs">
                                            {copiedId === key.id ? (
                                                <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                                            ) : (
                                                <Copy className="size-3.5" />
                                            )}
                                            Copy public key
                                        </DropdownMenuItem>
                                    </CardMenu>
                                </CardHeader>
                                <CardBody className="truncate font-mono">
                                    {key.fingerprint ??
                                        (key.public_key ? (
                                            <PublicKeyPreview pubKey={key.public_key} />
                                        ) : (
                                            'Private key only'
                                        ))}
                                </CardBody>
                                <CardFooter at={key.updated_at ?? key.created_at}>
                                    <KeyTypeBadge pubKey={key.public_key} />
                                </CardFooter>
                            </ViewCard>
                        ))}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="ssh-keys"
                        head={
                            <>
                                <Th first>Name</Th>
                                <Th width={110}>Type</Th>
                                <Th className="max-lg:hidden">Public key</Th>
                                <Th width={130} className="max-md:hidden">
                                    Added
                                </Th>
                                <Th align="right" width={64}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="key" />}
                    >
                        {pagination.paged.map((key) => (
                            <Tr key={key.id} onClick={() => openView(key)}>
                                <Td first>
                                    <CellTitle
                                        icon={<SshKeyIcon id={key.id} />}
                                        title={key.name}
                                        subtitle={key.fingerprint}
                                        mono
                                    />
                                </Td>
                                <Td>
                                    <KeyTypeBadge pubKey={key.public_key} />
                                </Td>
                                <Td mono muted className="max-lg:hidden">
                                    <PublicKeyPreview pubKey={key.public_key} />
                                </Td>
                                <Td muted className="max-md:hidden">
                                    {new Date(key.created_at).toLocaleDateString()}
                                </Td>
                                <Td align="right">
                                    <RowMenu
                                        label={key.name}
                                        onEdit={() => openEdit(key)}
                                        onDelete={() => setDeleteTarget(key)}
                                    >
                                        <DropdownMenuItem onClick={() => openView(key)} className="gap-2 text-xs">
                                            <Eye className="size-3.5" /> View
                                        </DropdownMenuItem>
                                        <DropdownMenuItem onClick={() => copyKey(key)} className="gap-2 text-xs">
                                            {copiedId === key.id ? (
                                                <Check className="size-3.5 text-success" />
                                            ) : (
                                                <Copy className="size-3.5" />
                                            )}{' '}
                                            Copy public key
                                        </DropdownMenuItem>
                                    </RowMenu>
                                </Td>
                            </Tr>
                        ))}
                    </DataTable>
                )}
            </ListRegion>

            {/* OpenOxide SshKeyCreateSheet */}
            <Sheet
                open={createOpen}
                onOpenChange={(open) => {
                    setCreateOpen(open);
                    if (!open) reset();
                }}
            >
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>New SSH Key</SheetTitle>
                        <SheetDescription>Add an existing key pair or generate a new one.</SheetDescription>
                    </SheetHeader>

                    <form
                        id="ssh-key-form"
                        onSubmit={submit}
                        className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6"
                    >
                        <div className="flex flex-col gap-1.5">
                            <label htmlFor="ssh-key-name" className="text-xs font-semibold text-foreground">
                                Name
                            </label>
                            <input
                                id="ssh-key-name"
                                type="text"
                                placeholder="e.g. Production Server Key"
                                value={data.name}
                                onChange={(e) => setData('name', e.target.value)}
                                disabled={processing}
                                className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground focus:border-ring focus:outline-none"
                                required
                                autoFocus
                            />
                            {errors.name && <p className="text-xs text-danger">{errors.name}</p>}
                        </div>

                        <div className="grid grid-cols-2 gap-2.5">
                            {(['ed25519', 'rsa'] as const).map((type) => (
                                <Button
                                    key={type}
                                    type="button"
                                    variant="outline"
                                    onClick={() => handleGeneratePair(type)}
                                    disabled={generating || processing}
                                    className="font-medium"
                                >
                                    {generating ? (
                                        <RefreshCw className="size-3.5 animate-spin" />
                                    ) : (
                                        <Sparkles className="size-3.5" />
                                    )}
                                    {type === 'ed25519' ? 'Generate ED25519' : 'Generate RSA 4096'}
                                </Button>
                            ))}
                        </div>

                        <div className="flex flex-col gap-1.5">
                            <label htmlFor="ssh-key-private" className="text-xs font-semibold text-foreground">
                                Private Key (PEM / OpenSSH)
                            </label>
                            <textarea
                                id="ssh-key-private"
                                placeholder="-----BEGIN OPENSSH PRIVATE KEY-----..."
                                value={data.private_key}
                                onChange={(e) => setData('private_key', e.target.value)}
                                disabled={processing}
                                required
                                rows={5}
                                className="max-h-40 min-h-[96px] w-full overflow-y-auto rounded-lg border border-input bg-card p-3 font-mono text-xs break-all text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                            />
                            {errors.private_key && <p className="text-xs text-danger">{errors.private_key}</p>}
                        </div>

                        <div className="flex flex-col gap-1.5">
                            <label htmlFor="ssh-key-public" className="text-xs font-semibold text-foreground">
                                Public Key
                            </label>
                            <textarea
                                id="ssh-key-public"
                                placeholder="ssh-ed25519 AAAAC3NzaC1lZDI1NTE5..."
                                value={data.public_key}
                                onChange={(e) => setData('public_key', e.target.value)}
                                disabled={processing}
                                rows={3}
                                className="max-h-32 min-h-[64px] w-full overflow-y-auto rounded-lg border border-input bg-card p-3 font-mono text-xs break-all text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                            />
                        </div>

                        {authorizeCommand && (
                            <div className="overflow-hidden rounded-lg border border-border bg-[#0d1117]">
                                <div className="flex items-center justify-between border-b border-white/10 px-3 py-2">
                                    <span className="flex items-center gap-1.5 text-xs font-medium text-[#e6edf3]">
                                        <Terminal className="size-3.5 text-[#8b949e]" />
                                        Authorize on Server
                                    </span>
                                    <button
                                        type="button"
                                        onClick={copyAuthorizeCommand}
                                        className="flex items-center gap-1 text-xs text-[#8b949e] hover:text-[#e6edf3]"
                                    >
                                        {copiedAuth ? (
                                            <>
                                                <Check className="size-3 text-[#7ee787]" />
                                                Copied
                                            </>
                                        ) : (
                                            <>
                                                <Copy className="size-3" />
                                                Copy
                                            </>
                                        )}
                                    </button>
                                </div>
                                <pre className="overflow-x-auto p-3 font-mono text-[11px] leading-relaxed break-all whitespace-pre-wrap">
                                    <HighlightedAuthorizeCmd pubKey={data.public_key} />
                                </pre>
                            </div>
                        )}
                    </form>

                    <SheetFooter>
                        <Button
                            type="submit"
                            form="ssh-key-form"
                            disabled={processing || !data.name.trim() || !data.private_key.trim()}
                            className="h-10 gap-1.5 px-5"
                        >
                            {processing ? (
                                <>
                                    <Loader2 className="size-3.5 animate-spin" />
                                    Saving…
                                </>
                            ) : (
                                <span>Save</span>
                            )}
                        </Button>
                    </SheetFooter>
                </SheetContent>
            </Sheet>

            <Sheet open={!!editTarget} onOpenChange={(open) => !open && openEdit(null)}>
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>Edit SSH Key</SheetTitle>
                        <SheetDescription>
                            Rename this key or replace its key material. The fingerprint is recomputed on save.
                        </SheetDescription>
                    </SheetHeader>
                    <form
                        id="ssh-key-edit-form"
                        onSubmit={submitEdit}
                        className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6"
                    >
                        <div className="flex flex-col gap-1.5">
                            <label htmlFor="ssh-key-edit-name" className="text-xs font-semibold text-foreground">
                                Name
                            </label>
                            <input
                                id="ssh-key-edit-name"
                                type="text"
                                value={editForm.data.name}
                                onChange={(e) => editForm.setData('name', e.target.value)}
                                disabled={editForm.processing}
                                className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground focus:border-ring focus:outline-none"
                                required
                                autoFocus
                            />
                            {editForm.errors.name && <p className="text-xs text-danger">{editForm.errors.name}</p>}
                        </div>
                        <div className="flex flex-col gap-1.5">
                            <label htmlFor="ssh-key-edit-public" className="text-xs font-semibold text-foreground">
                                Public Key
                            </label>
                            <textarea
                                id="ssh-key-edit-public"
                                placeholder="ssh-ed25519 AAAAC3NzaC1lZDI1NTE5..."
                                value={editForm.data.public_key}
                                onChange={(e) => editForm.setData('public_key', e.target.value)}
                                disabled={editForm.processing}
                                rows={3}
                                className="max-h-32 min-h-[64px] w-full overflow-y-auto rounded-lg border border-input bg-card p-3 font-mono text-xs break-all text-foreground focus:border-ring focus:outline-none"
                            />
                            {editForm.errors.public_key && (
                                <p className="text-xs text-danger">{editForm.errors.public_key}</p>
                            )}
                        </div>
                        <div className="flex flex-col gap-1.5">
                            <div className="flex items-center justify-between">
                                <label htmlFor="ssh-key-edit-private" className="text-xs font-semibold text-foreground">
                                    Private Key
                                </label>
                                <button
                                    type="button"
                                    onClick={() => setRevealPrivate((v) => !v)}
                                    className="flex items-center gap-1 text-xs text-muted-foreground hover:text-foreground"
                                >
                                    {revealPrivate ? <EyeOff className="size-3" /> : <Eye className="size-3" />}
                                    {revealPrivate ? 'Hide' : 'Reveal'}
                                </button>
                            </div>
                            <textarea
                                id="ssh-key-edit-private"
                                placeholder={detailsLoading ? 'Loading…' : '-----BEGIN OPENSSH PRIVATE KEY-----...'}
                                value={editForm.data.private_key}
                                onChange={(e) => editForm.setData('private_key', e.target.value)}
                                disabled={editForm.processing || detailsLoading}
                                rows={5}
                                spellCheck={false}
                                style={
                                    revealPrivate ? undefined : ({ WebkitTextSecurity: 'disc' } as React.CSSProperties)
                                }
                                className="max-h-40 min-h-[96px] w-full overflow-y-auto rounded-lg border border-input bg-card p-3 font-mono text-xs break-all text-foreground focus:border-ring focus:outline-none"
                            />
                            {editForm.errors.private_key && (
                                <p className="text-xs text-danger">{editForm.errors.private_key}</p>
                            )}
                        </div>
                    </form>
                    <SheetFooter>
                        <Button
                            type="submit"
                            form="ssh-key-edit-form"
                            disabled={editForm.processing || detailsLoading || !editForm.data.name.trim()}
                            className="h-10 gap-1.5 px-5"
                        >
                            {editForm.processing ? (
                                <>
                                    <Loader2 className="size-3.5 animate-spin" />
                                    Saving…
                                </>
                            ) : (
                                <span>Save Changes</span>
                            )}
                        </Button>
                    </SheetFooter>
                </SheetContent>
            </Sheet>

            {/* View SSH Key Sheet */}
            <Sheet
                open={!!viewTarget}
                onOpenChange={(open) => {
                    if (!open) openView(null);
                }}
            >
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>{viewTarget?.name}</SheetTitle>
                        <SheetDescription>
                            Public and private key, SHA-256 fingerprint, and server authorization command.
                        </SheetDescription>
                    </SheetHeader>
                    {viewTarget && (
                        <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                            {viewTarget.fingerprint && (
                                <div className="flex flex-col gap-1.5">
                                    <div className="flex items-center justify-between">
                                        <span className="text-xs font-semibold text-foreground">Fingerprint</span>
                                        <KeyTypeBadge pubKey={viewTarget.public_key} />
                                    </div>
                                    <code className="rounded-lg border border-border bg-[#0d1117] px-3 py-2 font-mono text-xs break-all text-[#7ee787]">
                                        {viewTarget.fingerprint}
                                    </code>
                                </div>
                            )}
                            <div className="flex flex-col gap-1.5">
                                <div className="flex items-center justify-between">
                                    <span className="text-xs font-semibold text-foreground">Public Key</span>
                                    <div className="flex items-center gap-1">
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            onClick={() => copyKey(viewTarget)}
                                        >
                                            {copiedId === viewTarget.id ? (
                                                <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                                            ) : (
                                                <Copy className="size-3.5" />
                                            )}
                                            {copiedId === viewTarget.id ? 'Copied' : 'Copy'}
                                        </Button>
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            onClick={() => {
                                                const blob = new Blob([viewTarget.public_key], {
                                                    type: 'text/plain',
                                                });
                                                const url = URL.createObjectURL(blob);
                                                const a = document.createElement('a');
                                                a.href = url;
                                                a.download = `${viewTarget.name.toLowerCase().replace(/\s+/g, '_')}.pub`;
                                                a.click();
                                                URL.revokeObjectURL(url);
                                            }}
                                        >
                                            <Download className="size-3.5" />
                                            .pub
                                        </Button>
                                    </div>
                                </div>
                                <pre className="rounded-lg border border-border bg-[#0d1117] p-3 font-mono text-xs break-all whitespace-pre-wrap">
                                    <HighlightedPublicKey pubKey={viewTarget.public_key} />
                                </pre>
                            </div>
                            <div className="flex flex-col gap-1.5">
                                <div className="flex items-center justify-between">
                                    <span className="text-xs font-semibold text-foreground">Private Key</span>
                                    <div className="flex items-center gap-1">
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            disabled={!details}
                                            onClick={() => setRevealPrivate((v) => !v)}
                                        >
                                            {revealPrivate ? (
                                                <EyeOff className="size-3.5" />
                                            ) : (
                                                <Eye className="size-3.5" />
                                            )}
                                            {revealPrivate ? 'Hide' : 'Reveal'}
                                        </Button>
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="sm"
                                            disabled={!details}
                                            onClick={copyPrivateKey}
                                        >
                                            {copiedPrivate ? (
                                                <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                                            ) : (
                                                <Copy className="size-3.5" />
                                            )}
                                            {copiedPrivate ? 'Copied' : 'Copy'}
                                        </Button>
                                    </div>
                                </div>
                                <pre className="max-h-48 overflow-y-auto rounded-lg border border-border bg-[#0d1117] p-3 font-mono text-xs break-all whitespace-pre-wrap text-[#e6edf3]">
                                    {detailsLoading || !details
                                        ? 'Loading…'
                                        : revealPrivate
                                          ? details.private_key
                                          : '•'.repeat(48)}
                                </pre>
                            </div>
                            <div className="overflow-hidden rounded-lg border border-border bg-[#0d1117]">
                                <div className="flex items-center justify-between border-b border-white/10 px-3 py-2">
                                    <span className="flex items-center gap-1.5 text-xs font-medium text-[#e6edf3]">
                                        <Terminal className="size-3.5 text-[#8b949e]" />
                                        Authorize on Server
                                    </span>
                                    <button
                                        type="button"
                                        onClick={async () => {
                                            const command = `mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo "${viewTarget.public_key.trim()}" >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys`;
                                            if (!(await copyText(command))) return;
                                            setCopiedAuth(true);
                                            toast.success('Authorize command copied!');
                                            setTimeout(() => setCopiedAuth(false), 1500);
                                        }}
                                        className="flex items-center gap-1 text-xs text-[#8b949e] hover:text-[#e6edf3]"
                                    >
                                        {copiedAuth ? (
                                            <>
                                                <Check className="size-3 text-[#7ee787]" />
                                                Copied
                                            </>
                                        ) : (
                                            <>
                                                <Copy className="size-3" />
                                                Copy
                                            </>
                                        )}
                                    </button>
                                </div>
                                <pre className="overflow-x-auto p-3 font-mono text-[11px] leading-relaxed break-all whitespace-pre-wrap">
                                    <HighlightedAuthorizeCmd pubKey={viewTarget.public_key} />
                                </pre>
                            </div>
                        </div>
                    )}
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                onConfirm={confirmDelete}
                title="Delete SSH Key"
                description={`Are you sure you want to delete "${deleteTarget?.name}"? Servers using this key will lose SSH access.`}
            />
        </>
    );
}
