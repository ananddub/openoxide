import { RowMenu } from '../components/ListKit';
import { Head, router, useForm, useHttp } from '@inertiajs/react';
import {
    Check,
    Copy,
    Download,
    Eye,
    EyeOff,
    Filter,
    Loader2,
    Pencil,
    Plus,
    RefreshCw,
    Sparkles,
    SquareTerminal,
} from 'lucide-react';
import {
    type CSSProperties,
    Fragment,
    type FormEvent,
    type ReactNode,
    type TextareaHTMLAttributes,
    useMemo,
    useState,
} from 'react';
import { useRetained } from '../hooks/useRetained';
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
import { cn } from '../lib/utils';
import { DataTable, PaginationFooter, Th, Tr, Td, usePagination, CellTitle } from '../components/ui/table';
import { type SearchSelectOption } from '../components/ui/search-select';
import { SshKeyIcon } from '../components/shared/ResourceIcons';
import { allOption } from '../components/shared/OptionIcons';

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

const GENERATORS = [
    { type: 'rsa2048', label: 'RSA 2048' },
    { type: 'ed25519', label: 'Ed25519' },
] as const;

type GeneratedKeyType = (typeof GENERATORS)[number]['type'];

function getKeyType(pubKey: string): string {
    const trimmed = pubKey.trim();
    if (trimmed.startsWith('ssh-ed25519')) return 'ED25519';
    if (trimmed.startsWith('ssh-rsa')) return 'RSA';
    if (trimmed.startsWith('ecdsa-')) return 'ECDSA';
    return 'KEY';
}

const KEY_TYPE_DOT_COLORS: Record<string, string> = {
    ED25519: 'bg-primary',
    RSA: 'bg-primary/50',
    ECDSA: 'bg-foreground/40',
};

function KeyTypeDot({ keyType }: { keyType: string }) {
    const dotColor = KEY_TYPE_DOT_COLORS[keyType] ?? 'bg-muted-foreground/50';
    return <span className={`size-1.5 rounded-full ${dotColor}`} aria-hidden="true" />;
}

const TYPE_FILTERS: ReadonlyArray<SearchSelectOption & { value: TypeFilter }> = [
    allOption('All', 'All Types', Filter),
    { value: 'RSA', label: 'RSA', icon: <KeyTypeDot keyType="RSA" /> },
    { value: 'ED25519', label: 'Ed25519', icon: <KeyTypeDot keyType="ED25519" /> },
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
            <span className="shrink-0 font-medium text-primary">{algorithm}</span>
            <span className="min-w-0 truncate">{trimmed.slice(algorithm.length).trimStart()}</span>
        </div>
    );
}

function downloadPublicKey(key: SshKey) {
    const url = URL.createObjectURL(new Blob([key.public_key], { type: 'text/plain' }));
    const a = document.createElement('a');
    a.href = url;
    a.download = `${key.name.toLowerCase().replace(/\s+/g, '_')}.pub`;
    a.click();
    URL.revokeObjectURL(url);
}

const PANEL_ACTION_CLS =
    'inline-flex h-6 cursor-pointer items-center gap-1 rounded-md px-1.5 text-[11px] font-medium text-muted-foreground transition-colors outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40 disabled:pointer-events-none disabled:opacity-40';

function CopyButton({ value, message, className }: { value: string; message?: string; className?: string }) {
    const [copied, setCopied] = useState(false);

    const copy = async () => {
        if (!(await copyText(value))) return;
        setCopied(true);
        if (message) toast.success(message);
        setTimeout(() => setCopied(false), 1500);
    };

    return (
        <button type="button" onClick={copy} disabled={!value} className={cn(PANEL_ACTION_CLS, className)}>
            {copied ? <Check className="size-3 text-primary" /> : <Copy className="size-3" />}
            <span aria-live="polite">{copied ? 'Copied' : 'Copy'}</span>
        </button>
    );
}

function RevealButton({ revealed, onToggle }: { revealed: boolean; onToggle: () => void }) {
    return (
        <button type="button" onClick={onToggle} className={PANEL_ACTION_CLS}>
            {revealed ? <EyeOff className="size-3" /> : <Eye className="size-3" />}
            {revealed ? 'Hide' : 'Reveal'}
        </button>
    );
}

function Pill({ children, tone }: { children: ReactNode; tone?: 'warning' }) {
    return (
        <span
            className={cn(
                'inline-flex shrink-0 items-center rounded-full border px-1.5 py-px font-mono text-[10px]',
                tone === 'warning'
                    ? 'border-warning-border bg-warning-bg text-warning'
                    : 'border-border text-muted-foreground',
            )}
        >
            {children}
        </span>
    );
}

interface KeyPanelProps {
    label: string;
    htmlFor?: string;
    status?: ReactNode;
    actions?: ReactNode;
    hint?: string;
    meta?: string;
    error?: string;
    children: ReactNode;
}

function KeyPanel({ label, htmlFor, status, actions, hint, meta, error, children }: KeyPanelProps) {
    const Title = htmlFor ? 'label' : 'span';

    return (
        <div className="flex min-w-0 flex-col gap-1.5">
            <div
                className={cn(
                    'overflow-hidden rounded-lg border bg-card transition-[border-color,box-shadow] has-[textarea:focus]:ring-2',
                    error
                        ? 'border-danger/60 has-[textarea:focus]:ring-danger/20'
                        : 'border-input has-[textarea:focus]:border-primary/50 has-[textarea:focus]:ring-primary/20',
                )}
            >
                <div className="flex min-h-9 items-center justify-between gap-2 border-b border-border bg-muted/50 py-1 pr-1.5 pl-3">
                    <div className="flex min-w-0 items-center gap-2">
                        <Title htmlFor={htmlFor} className="truncate text-xs font-semibold text-foreground">
                            {label}
                        </Title>
                        {status}
                    </div>
                    <div className="flex shrink-0 items-center gap-0.5">{actions}</div>
                </div>
                {children}
                {(hint || meta) && (
                    <div className="flex items-center justify-between gap-3 border-t border-border/60 px-3 py-1.5 text-[11px] text-muted-foreground">
                        <span className="min-w-0">{hint}</span>
                        <span className="shrink-0 font-mono text-[10px] tabular-nums">{meta}</span>
                    </div>
                )}
            </div>
            {error && <p className="text-xs text-danger">{error}</p>}
        </div>
    );
}

function keySize(value: string): string | undefined {
    const trimmed = value.trim();
    if (!trimmed) return undefined;
    const lines = trimmed.split('\n').length;
    return `${lines} ${lines === 1 ? 'line' : 'lines'} · ${trimmed.length.toLocaleString()} chars`;
}

const KEY_TEXT_CLS = 'p-3 font-mono text-[11px] leading-[1.7] break-all whitespace-pre-wrap';
const PEM_MARKER = /^-----(BEGIN|END) [A-Z0-9 ]+-----$/;

function highlightPrivateKey(value: string): ReactNode[] {
    return value.split('\n').map((line, i, all) => {
        const marker = PEM_MARKER.test(line.trim());
        return (
            <Fragment key={i}>
                <span className={marker ? 'font-semibold text-primary' : 'text-foreground/70'}>{line}</span>
                {i < all.length - 1 && '\n'}
            </Fragment>
        );
    });
}

function highlightPublicKey(value: string): ReactNode[] {
    return value.split('\n').map((line, i, all) => {
        const match = /^(\s*)(\S+)(\s+)?(\S+)?(\s+[\s\S]*)?$/.exec(line);
        return (
            <Fragment key={i}>
                {match ? (
                    <>
                        {match[1]}
                        <span className="font-semibold text-primary">{match[2]}</span>
                        {match[3]}
                        <span className="text-foreground/70">{match[4]}</span>
                        <span className="text-success">{match[5]}</span>
                    </>
                ) : (
                    line
                )}
                {i < all.length - 1 && '\n'}
            </Fragment>
        );
    });
}

/** Read-only highlighted key text; scrolls inside its own max height. */
function KeyCode({ children, className }: { children: ReactNode; className: string }) {
    return <pre className={cn(KEY_TEXT_CLS, 'overflow-y-auto text-foreground', className)}>{children}</pre>;
}

/**
 * Editable textarea with a highlighted <pre> layered underneath in the same grid cell.
 * Both share identical metrics and the wrapper (not the textarea) scrolls, so they cannot drift apart.
 */
function HighlightedTextarea({
    highlighted,
    plain,
    wrapperClassName,
    className,
    style,
    ...props
}: Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, 'value'> & {
    value: string;
    highlighted: ReactNode;
    plain?: boolean;
    wrapperClassName: string;
}) {
    const { value } = props;
    const overlay = !plain && !!value;

    return (
        <div className={cn('grid overflow-y-auto', wrapperClassName)}>
            {overlay && (
                <pre
                    aria-hidden="true"
                    className={cn(KEY_TEXT_CLS, 'pointer-events-none col-start-1 row-start-1 min-w-0 text-foreground')}
                >
                    {highlighted}
                    {'\n'}
                </pre>
            )}
            <textarea
                {...props}
                style={style}
                className={cn(
                    KEY_TEXT_CLS,
                    'col-start-1 row-start-1 block field-sizing-content h-full min-h-full w-full min-w-0 resize-none overflow-hidden border-0 bg-transparent placeholder:text-muted-foreground/60 focus:outline-none disabled:opacity-60',
                    overlay ? 'text-transparent caret-foreground' : 'text-foreground',
                    className,
                )}
            />
        </div>
    );
}

interface KeyEditorProps {
    id: string;
    value: string;
    onChange: (value: string) => void;
    disabled?: boolean;
    error?: string;
}

function PrivateKeyEditor({
    id,
    value,
    onChange,
    disabled,
    error,
    publicKey,
    placeholder = '-----BEGIN OPENSSH PRIVATE KEY-----',
    required,
    defaultRevealed = false,
}: KeyEditorProps & {
    publicKey: string;
    placeholder?: string;
    required?: boolean;
    defaultRevealed?: boolean;
}) {
    const [revealed, setRevealed] = useState(defaultRevealed);
    const isOpenSsh = value.trim().startsWith('-----BEGIN OPENSSH PRIVATE KEY-----');

    return (
        <KeyPanel
            label="Private Key"
            htmlFor={id}
            status={
                value.trim() &&
                (isOpenSsh ? (
                    <>
                        <Pill>OpenSSH</Pill>
                        {publicKey.trim() && <KeyTypeBadge pubKey={publicKey} />}
                    </>
                ) : (
                    <Pill tone="warning">Not OpenSSH</Pill>
                ))
            }
            actions={
                value && (
                    <>
                        <RevealButton revealed={revealed} onToggle={() => setRevealed((v) => !v)} />
                        <CopyButton value={value} message="Private key copied!" />
                    </>
                )
            }
            hint="No passphrase. PEM and PKCS are not accepted."
            meta={keySize(value)}
            error={error}
        >
            <HighlightedTextarea
                id={id}
                placeholder={placeholder}
                value={value}
                onChange={(e) => onChange(e.target.value)}
                disabled={disabled}
                required={required}
                rows={6}
                spellCheck={false}
                autoComplete="off"
                highlighted={highlightPrivateKey(value)}
                plain={!revealed}
                wrapperClassName="max-h-52 min-h-28"
                // The mask would also turn the placeholder into dots.
                style={revealed || !value ? undefined : ({ WebkitTextSecurity: 'disc' } as CSSProperties)}
            />
        </KeyPanel>
    );
}

function PublicKeyEditor({ id, value, onChange, disabled, error }: KeyEditorProps) {
    return (
        <KeyPanel
            label="Public Key"
            htmlFor={id}
            status={value.trim() && <KeyTypeBadge pubKey={value} />}
            actions={value.trim() && <CopyButton value={value.trim()} />}
            meta={value.trim() ? `${value.trim().length.toLocaleString()} chars` : undefined}
            error={error}
        >
            <HighlightedTextarea
                id={id}
                placeholder="ssh-rsa AAAAB3NzaC1yc2E…"
                value={value}
                onChange={(e) => onChange(e.target.value)}
                disabled={disabled}
                rows={3}
                spellCheck={false}
                autoComplete="off"
                highlighted={highlightPublicKey(value)}
                wrapperClassName="max-h-40 min-h-[4.5rem]"
            />
        </KeyPanel>
    );
}

function PrivateKeyViewer({ value, loading }: { value: string; loading: boolean }) {
    const [revealed, setRevealed] = useState(false);

    return (
        <KeyPanel
            label="Private Key"
            status={value && <Pill>OpenSSH</Pill>}
            actions={
                value && (
                    <>
                        <RevealButton revealed={revealed} onToggle={() => setRevealed((v) => !v)} />
                        <CopyButton value={value} message="Private key copied!" />
                    </>
                )
            }
            meta={keySize(value)}
        >
            <KeyCode className="max-h-52">
                {value ? (
                    revealed ? (
                        highlightPrivateKey(value.trim())
                    ) : (
                        <span className="tracking-widest text-muted-foreground select-none">{'•'.repeat(32)}</span>
                    )
                ) : (
                    <span className="text-muted-foreground">{loading ? 'Loading…' : 'Unavailable'}</span>
                )}
            </KeyCode>
        </KeyPanel>
    );
}

function AuthorizeCommand({ pubKey }: { pubKey: string }) {
    const key = pubKey.trim();
    if (!key) return null;

    const command = `mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo "${key}" >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys`;
    const program = (name: string) => <span className="font-semibold text-primary">{name}</span>;
    const muted = (token: string) => <span className="text-muted-foreground">{token}</span>;
    const path = '~/.ssh/authorized_keys';

    return (
        <div className="min-w-0 overflow-hidden rounded-lg border border-border bg-card">
            <div className="flex items-center justify-between gap-3 border-b border-border bg-muted/50 py-2 pr-2 pl-3">
                <div className="flex min-w-0 items-center gap-2.5">
                    <span className="flex size-7 shrink-0 items-center justify-center rounded-md bg-primary/10 text-primary">
                        <SquareTerminal className="size-4" />
                    </span>
                    <div className="min-w-0">
                        <p className="text-xs font-semibold text-foreground">Authorize on Server</p>
                        <p className="truncate text-[11px] text-muted-foreground">
                            Run once on the server, as the user you connect with.
                        </p>
                    </div>
                </div>
                <CopyButton value={command} message="Authorize command copied!" className="border border-border" />
            </div>
            <div className="flex gap-2 bg-muted/30 p-3 font-mono text-[11px] leading-[1.7] text-foreground">
                <span className="text-primary select-none" aria-hidden="true">
                    $
                </span>
                {/* Breaking after `&&` keeps a hand-selected copy runnable. */}
                <pre className="max-h-44 min-w-0 flex-1 overflow-y-auto break-all whitespace-pre-wrap">
                    {program('mkdir')} {muted('-p')} ~/.ssh {muted('&&')} {program('chmod')} {muted('700')} ~/.ssh{' '}
                    {muted('&&')}
                    {'\n'}
                    {program('echo')} <span className="text-foreground/70">&quot;{key}&quot;</span> {muted('>>')} {path}{' '}
                    {muted('&&')}
                    {'\n'}
                    {program('chmod')} {muted('600')} {path}
                </pre>
            </div>
        </div>
    );
}

export default function SshKeys({ keys }: { keys: SshKey[] }) {
    const [search, setSearch] = useState('');
    const [typeFilter, setTypeFilter] = useState<TypeFilter>('All');
    const [view, setView] = useViewMode('sshkeys', 'grid');
    const [createOpen, setCreateOpen] = useState(false);
    const [viewTarget, setViewTarget] = useState<SshKey | null>(null);
    const [editTarget, setEditTarget] = useState<SshKey | null>(null);
    const shownView = useRetained(viewTarget);
    const shownEdit = useRetained(editTarget);
    const editForm = useForm({ name: '', public_key: '', private_key: '' });
    const detailsHttp = useHttp<Record<string, never>, SshKeyDetails>({});
    const [details, setDetails] = useState<SshKeyDetails | null>(null);
    const [detailsLoading, setDetailsLoading] = useState(false);
    const [deleteTarget, setDeleteTarget] = useState<SshKey | null>(null);
    const [copiedId, setCopiedId] = useState<number | null>(null);

    const generateHttp = useHttp<{ key_type: GeneratedKeyType }, { private_key: string; public_key: string }>({
        key_type: 'rsa2048',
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

    const handleGeneratePair = (keyType: GeneratedKeyType) => {
        generateHttp.transform(() => ({ key_type: keyType }));
        void generateHttp.post('/ssh-keys/generate', {
            onSuccess: (pair) => {
                setData((prev) => {
                    const isAutoName = /^Auto-(?:RSA2048|ED25519)-\d{4}$/.test(prev.name);
                    return {
                        ...prev,
                        private_key: pair.private_key,
                        public_key: pair.public_key,
                        name:
                            !prev.name || isAutoName
                                ? `Auto-${keyType.toUpperCase()}-${Date.now().toString().slice(-4)}`
                                : prev.name,
                    };
                });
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

    const loadDetails = (key: SshKey, onLoaded?: (loaded: SshKeyDetails) => void) => {
        setDetails(null);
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
                description="Encrypted RSA and Ed25519 keys used to authenticate with your remote servers."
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
                                    icon={<SshKeyIcon />}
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
                                                <Check className="size-3.5 text-primary" />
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
                                    <CellTitle icon={<SshKeyIcon />} title={key.name} subtitle={key.fingerprint} mono />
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
                                                <Check className="size-3.5 text-primary" />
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
            <Sheet open={createOpen} onOpenChange={setCreateOpen} onOpenChangeComplete={(open) => !open && reset()}>
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>New SSH Key</SheetTitle>
                        <SheetDescription>Add an existing key pair or generate a new one.</SheetDescription>
                    </SheetHeader>

                    <form
                        id="ssh-key-form"
                        onSubmit={submit}
                        className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6 *:shrink-0"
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
                                className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground transition-[border-color,box-shadow] focus:border-primary/50 focus:ring-2 focus:ring-primary/20 focus:outline-none"
                                required
                                autoFocus
                            />
                            {errors.name && <p className="text-xs text-danger">{errors.name}</p>}
                        </div>

                        <div className="flex flex-col gap-1.5">
                            <div className="grid grid-cols-2 gap-2.5">
                                {GENERATORS.map(({ type, label }) => (
                                    <Button
                                        key={type}
                                        type="button"
                                        variant={type === 'rsa2048' ? 'default' : 'outline'}
                                        onClick={() => handleGeneratePair(type)}
                                        disabled={generating || processing}
                                        className="font-medium"
                                    >
                                        {generating ? (
                                            <RefreshCw className="size-3.5 animate-spin" />
                                        ) : (
                                            <Sparkles className="size-3.5" />
                                        )}
                                        {label}
                                    </Button>
                                ))}
                            </div>
                            <p className="text-[11px] text-muted-foreground">
                                RSA (2048-bit) is the default. Ed25519 is smaller and faster on servers that support it.
                            </p>
                        </div>

                        <PrivateKeyEditor
                            id="ssh-key-private"
                            value={data.private_key}
                            onChange={(value) => setData('private_key', value)}
                            publicKey={data.public_key}
                            disabled={processing}
                            error={errors.private_key}
                            required
                            defaultRevealed
                        />
                        <PublicKeyEditor
                            id="ssh-key-public"
                            value={data.public_key}
                            onChange={(value) => setData('public_key', value)}
                            disabled={processing}
                            error={errors.public_key}
                        />
                        <AuthorizeCommand pubKey={data.public_key} />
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

            <Sheet open={!!editTarget} onOpenChange={(open) => !open && setEditTarget(null)}>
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
                        className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6 *:shrink-0"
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
                                className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground transition-[border-color,box-shadow] focus:border-primary/50 focus:ring-2 focus:ring-primary/20 focus:outline-none"
                                required
                                autoFocus
                            />
                            {editForm.errors.name && <p className="text-xs text-danger">{editForm.errors.name}</p>}
                        </div>
                        <PrivateKeyEditor
                            key={shownEdit?.id}
                            id="ssh-key-edit-private"
                            value={editForm.data.private_key}
                            onChange={(value) => editForm.setData('private_key', value)}
                            publicKey={editForm.data.public_key}
                            placeholder={detailsLoading ? 'Loading…' : undefined}
                            disabled={editForm.processing || detailsLoading}
                            error={editForm.errors.private_key}
                        />
                        <PublicKeyEditor
                            id="ssh-key-edit-public"
                            value={editForm.data.public_key}
                            onChange={(value) => editForm.setData('public_key', value)}
                            disabled={editForm.processing}
                            error={editForm.errors.public_key}
                        />
                        <AuthorizeCommand pubKey={editForm.data.public_key} />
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
                onOpenChange={(open) => !open && setViewTarget(null)}
                onOpenChangeComplete={(open) => !open && setDetails(null)}
            >
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>{shownView?.name}</SheetTitle>
                        <SheetDescription>
                            Public and private key, SHA-256 fingerprint, and server authorization command.
                        </SheetDescription>
                    </SheetHeader>
                    {shownView && (
                        <>
                            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6 *:shrink-0">
                                {shownView.fingerprint && (
                                    <KeyPanel
                                        label="Fingerprint"
                                        status={<KeyTypeBadge pubKey={shownView.public_key} />}
                                        actions={<CopyButton value={shownView.fingerprint} />}
                                    >
                                        <code className="block px-3 py-2.5 font-mono text-[11px] break-all text-foreground">
                                            {shownView.fingerprint}
                                        </code>
                                    </KeyPanel>
                                )}
                                <PrivateKeyViewer
                                    key={shownView.id}
                                    value={details?.private_key ?? ''}
                                    loading={detailsLoading}
                                />
                                <KeyPanel
                                    label="Public Key"
                                    status={<Pill>OpenSSH</Pill>}
                                    actions={
                                        <>
                                            <CopyButton
                                                value={shownView.public_key.trim()}
                                                message={`"${shownView.name}" copied!`}
                                            />
                                            <button
                                                type="button"
                                                onClick={() => downloadPublicKey(shownView)}
                                                disabled={!shownView.public_key}
                                                className={PANEL_ACTION_CLS}
                                            >
                                                <Download className="size-3" />
                                                .pub
                                            </button>
                                        </>
                                    }
                                >
                                    <KeyCode className="max-h-40">
                                        {shownView.public_key.trim() ? (
                                            highlightPublicKey(shownView.public_key.trim())
                                        ) : (
                                            <span className="text-muted-foreground">No public key stored.</span>
                                        )}
                                    </KeyCode>
                                </KeyPanel>
                                <AuthorizeCommand pubKey={shownView.public_key} />
                            </div>
                            <SheetFooter>
                                <Button
                                    type="button"
                                    variant="outline"
                                    onClick={() => {
                                        openView(null);
                                        openEdit(shownView);
                                    }}
                                    className="h-10 gap-1.5 px-5"
                                >
                                    <Pencil className="size-3.5" />
                                    Edit key
                                </Button>
                            </SheetFooter>
                        </>
                    )}
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                onConfirm={confirmDelete}
                title="Delete SSH Key"
                description={`Are you sure you want to delete "${deleteTarget?.name}"? A key that servers or Git providers still use cannot be deleted.`}
            />
        </>
    );
}
