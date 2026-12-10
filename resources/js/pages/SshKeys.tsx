import { Head, router, useForm, useHttp } from '@inertiajs/react';
import {
    Check,
    Copy,
    Download,
    Eye,
    Filter,
    Key,
    Loader2,
    Plus,
    RefreshCw,
    ShieldCheck,
    Sparkles,
    Terminal,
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
    ClearFilters,
} from '../components/ListKit';
import { Button } from '../components/ui/button';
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
    RowActions,
    RowAction,
} from '../components/ui/table';

interface SshKey {
    id: number;
    name: string;
    public_key: string;
    fingerprint?: string | null;
    created_at: string;
}

const KEY_COLORS = [
    'border-sky-500/20 bg-sky-500/10 text-sky-700 dark:text-sky-400',
    'border-emerald-500/20 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400',
    'border-amber-500/20 bg-amber-500/10 text-amber-700 dark:text-amber-400',
    'border-purple-500/20 bg-purple-500/10 text-purple-700 dark:text-purple-400',
];

const TYPE_FILTERS = [
    { value: 'All', label: 'All Types' },
    { value: 'ED25519', label: 'Ed25519' },
    { value: 'RSA', label: 'RSA' },
    { value: 'ECDSA', label: 'ECDSA' },
] as const;

type TypeFilter = (typeof TYPE_FILTERS)[number]['value'];

function getKeyType(pubKey: string): string {
    const trimmed = pubKey.trim();
    if (trimmed.startsWith('ssh-ed25519')) return 'ED25519';
    if (trimmed.startsWith('ssh-rsa')) return 'RSA';
    if (trimmed.startsWith('ecdsa-')) return 'ECDSA';
    return 'KEY';
}

function KeyIcon({ index }: { index: number }) {
    return (
        <span
            className={`flex size-8 shrink-0 items-center justify-center rounded-md border ${KEY_COLORS[index % KEY_COLORS.length]}`}
        >
            <Key className="size-4" />
        </span>
    );
}

function KeyTypeBadge({ pubKey }: { pubKey: string }) {
    return (
        <span className="inline-flex shrink-0 items-center gap-1 rounded-full border border-emerald-500/25 bg-emerald-500/10 px-2 py-0.5 font-mono text-[10px] text-emerald-700 dark:text-emerald-400">
            <ShieldCheck className="size-2.5" />
            {getKeyType(pubKey)}
        </span>
    );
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
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [createOpen, setCreateOpen] = useState(false);
    const [viewTarget, setViewTarget] = useState<SshKey | null>(null);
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
                            label={TYPE_FILTERS.find((f) => f.value === typeFilter)?.label}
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
                        {filtered.map((key, idx) => (
                            <div
                                key={key.id}
                                className="group flex min-h-[124px] flex-col justify-between gap-3.5 rounded-lg border bg-card p-4 transition-colors hover:bg-accent/60"
                            >
                                <div className="flex items-start justify-between gap-2.5">
                                    <div className="flex min-w-0 items-center gap-3">
                                        <KeyIcon index={idx} />
                                        <div className="flex min-w-0 flex-col">
                                            <h3 className="truncate text-sm font-semibold text-foreground">
                                                {key.name}
                                            </h3>
                                            <span className="mt-0.5 truncate font-mono text-xs text-muted-foreground">
                                                {key.fingerprint || key.public_key || 'Private key only'}
                                            </span>
                                        </div>
                                    </div>
                                    <div className="flex shrink-0 items-center gap-1">
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="icon"
                                            onClick={() => setViewTarget(key)}
                                            className="size-7 text-muted-foreground hover:text-foreground"
                                            title="View details"
                                        >
                                            <Eye className="size-3.5" />
                                        </Button>
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="icon"
                                            onClick={() => copyKey(key)}
                                            className="size-7 text-muted-foreground hover:text-foreground"
                                            title="Copy public key"
                                        >
                                            {copiedId === key.id ? (
                                                <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                                            ) : (
                                                <Copy className="size-3.5" />
                                            )}
                                        </Button>
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="icon"
                                            onClick={() => setDeleteTarget(key)}
                                            className="size-7 text-muted-foreground hover:text-danger"
                                            title="Delete key"
                                        >
                                            <Trash2 className="size-3.5" />
                                        </Button>
                                    </div>
                                </div>
                                <div className="flex items-center gap-1.5">
                                    <KeyTypeBadge pubKey={key.public_key} />
                                </div>
                            </div>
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
                                <Th align="right" width={130}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="key" />}
                    >
                        {pagination.paged.map((key, idx) => (
                            <Tr key={key.id} onClick={() => setViewTarget(key)}>
                                <Td first>
                                    <CellTitle
                                        icon={<KeyIcon index={pagination.startIndex + idx} />}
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
                                    <RowActions>
                                        <RowAction label="View details" onClick={() => setViewTarget(key)}>
                                            <Eye className="size-3.5" />
                                        </RowAction>
                                        <RowAction label="Copy public key" onClick={() => copyKey(key)}>
                                            {copiedId === key.id ? (
                                                <Check className="size-3.5 text-success" />
                                            ) : (
                                                <Copy className="size-3.5" />
                                            )}
                                        </RowAction>
                                        <RowAction label="Delete key" danger onClick={() => setDeleteTarget(key)}>
                                            <Trash2 className="size-3.5" />
                                        </RowAction>
                                    </RowActions>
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

            {/* View SSH Key Sheet */}
            <Sheet
                open={!!viewTarget}
                onOpenChange={(open) => {
                    if (!open) setViewTarget(null);
                }}
            >
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>{viewTarget?.name}</SheetTitle>
                        <SheetDescription>
                            Public key, SHA-256 fingerprint, and server authorization command.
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
