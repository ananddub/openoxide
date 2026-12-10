import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { Check, Eye, EyeOff, Mail as MailIcon, Mails, MoreHorizontal, Plus, RefreshCw, X } from 'lucide-react';
import { type FormEvent, useMemo, useState } from 'react';
import {
    ConfirmDialog,
    ListRegion,
    SectionHeader,
    Toolbar,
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
import { Checkbox } from '../components/ui/checkbox';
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

interface MailProviderItem {
    id: number;
    name: string;
    kind: string;
    smtp_host: string | null;
    smtp_port: number;
    username: string | null;
    encryption: string;
    from_address: string;
    from_name: string | null;
    to_addresses: string | null;
    is_default: boolean;
    last_test_status?: string | null;
    last_tested_at?: string | null;
}

function statusTitle(status: TestStatus): string {
    if (status === 'testing') return 'Testing connection…';
    if (status === 'success') return 'Connected';
    if (status === 'failed') return 'Connection failed';
    return 'Not tested yet';
}

const INPUT_CLS =
    'flex h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50';

const PROVIDERS = [
    {
        id: 'smtp',
        label: 'SMTP Email',
        description: 'Send alerts and transactional emails over your own SMTP server.',
        icon: MailIcon,
        tile: 'bg-rose-500/10 text-rose-700 dark:text-rose-400',
    },
    {
        id: 'resend',
        label: 'Resend',
        description: 'Deliver emails through the Resend HTTP API.',
        icon: Mails,
        tile: 'bg-orange-500/10 text-orange-700 dark:text-orange-400',
    },
] as const;

const KIND_BRANDS: Record<string, Brand> = {
    smtp: { fallback: MailIcon },
    resend: { slug: 'resend', dark: true, fallback: Mails },
};
const kindBrand = (kind: string): Brand => KIND_BRANDS[kind] ?? { fallback: Mails };

export default function Mail({ providers }: { providers: MailProviderItem[] }) {
    const [view, setView] = useState<'list' | 'grid'>('list');
    const [search, setSearch] = useState('');
    const [kindFilter, setKindFilter] = useState<string>('all');
    const [testFilter, setTestFilter] = useState('all');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<MailProviderItem | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<MailProviderItem | null>(null);
    const [showSecret, setShowSecret] = useState(false);
    const [testState, setTestState] = useState<Record<number, TestStatus>>({});
    const [modalTestResult, setModalTestResult] = useState<{
        ok: boolean;
        message: string;
    } | null>(null);

    const modalTestHttp = useHttp();
    const testHttp = useHttp();

    const { data, setData, processing, errors, reset, clearErrors, transform, post, patch } = useForm({
        name: '',
        kind: 'smtp',
        smtp_host: '',
        smtp_port: '587',
        username: '',
        password: '',
        api_key: '',
        encryption: 'starttls',
        from_address: '',
        from_name: '',
        to_addresses: '',
        is_default: false,
    });

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return providers.filter((p) => {
            if (testFilter !== 'all' && testOutcome(p.last_test_status) !== testFilter) return false;
            if (kindFilter !== 'all' && p.kind !== kindFilter) return false;
            if (!q) return true;
            return (
                p.name.toLowerCase().includes(q) ||
                (p.smtp_host ?? '').toLowerCase().includes(q) ||
                p.from_address.toLowerCase().includes(q)
            );
        });
    }, [providers, search, kindFilter, testFilter]);

    const pagination = usePagination(filtered, 'mail-providers');

    const openCreate = () => {
        setEditing(null);
        reset();
        clearErrors();
        setModalTestResult(null);
        setShowSecret(false);
        setSheetOpen(true);
    };

    const openEdit = (item: MailProviderItem) => {
        setEditing(item);
        clearErrors();
        setModalTestResult(null);
        setShowSecret(false);
        setData({
            name: item.name,
            kind: item.kind,
            smtp_host: item.smtp_host ?? '',
            smtp_port: String(item.smtp_port || 587),
            username: item.username ?? '',
            password: '',
            api_key: '',
            encryption: item.encryption || 'starttls',
            from_address: item.from_address,
            from_name: item.from_name ?? '',
            to_addresses: item.to_addresses ?? '',
            is_default: item.is_default,
        });
        setSheetOpen(true);
    };

    const handleSubmit = (e: FormEvent) => {
        e.preventDefault();
        transform((form) => ({ ...form, smtp_port: Number(form.smtp_port) || 587 }));
        if (editing) {
            patch(`/mail-providers/${editing.id}`, { preserveScroll: true, onSuccess: () => setSheetOpen(false) });
        } else {
            post('/mail-providers', {
                preserveScroll: true,
                onSuccess: () => {
                    reset();
                    setSheetOpen(false);
                },
            });
        }
    };

    const handleTestInSheet = () => {
        setModalTestResult(null);
        modalTestHttp.setData({
            kind: data.kind,
            smtp_host: data.smtp_host,
            smtp_port: Number(data.smtp_port) || 587,
            username: data.username,
            password: data.password,
            api_key: data.api_key,
            from_address: data.from_address,
            to_addresses: data.to_addresses,
        });
        void modalTestHttp.post(
            '/mail-providers/test',
            connectionTestFeedback({
                strictSuccess: true,
                onResult: setModalTestResult,
            }),
        );
    };

    const handleTestSaved = (item: MailProviderItem) => {
        setTestState((prev) => ({ ...prev, [item.id]: 'testing' }));
        void testHttp.post(
            `/mail-providers/${item.id}/test`,
            connectionTestFeedback({
                successMessage: `${item.name} connected`,
                failureMessage: `${item.name} failed`,
                requestErrorMessage: `Connection test failed for ${item.name}`,
                onResult: ({ ok }) => setTestState((prev) => ({ ...prev, [item.id]: ok ? 'success' : 'failed' })),
                afterToast: () => router.reload({ only: ['providers'] }),
            }),
        );
    };

    const providerMeta = (kind: string) => PROVIDERS.find((p) => p.id === kind) ?? PROVIDERS[0];

    return (
        <>
            <Head title="Mail / SMTP" />
            <div data-slot="page-inset" className="mx-auto flex w-full max-w-[1600px] flex-col gap-5 px-6 pt-5 pb-10">
                <SectionHeader
                    title="Mail / SMTP"
                    description="Connect SMTP servers or Resend API keys to send deployment alerts and transactional emails."
                    action={
                        <Button onClick={openCreate} className="h-9 gap-1.5 px-3.5 text-xs font-semibold">
                            <Plus className="size-3.5" />
                            Add Mail Provider
                        </Button>
                    }
                />

                <Toolbar>
                    <ToolbarSearch value={search} onChange={setSearch} placeholder="Search mail providers..." />
                    <FilterMenu
                        title="Connection test"
                        value={testFilter}
                        onChange={setTestFilter}
                        options={TEST_OPTIONS}
                    />
                    {(search || kindFilter !== 'all' || testFilter !== 'all') && (
                        <ClearFilters
                            onClick={() => {
                                setSearch('');
                                setKindFilter('all');
                                setTestFilter('all');
                            }}
                        />
                    )}
                    <div className="flex items-center gap-2">
                        <Select value={kindFilter} onValueChange={(v) => setKindFilter(v ?? 'all')}>
                            <SelectTrigger className="h-9 w-44 bg-card text-xs">
                                <SelectValue>
                                    <IconLabel icon={<BrandIcon brand={kindBrand(kindFilter)} />}>
                                        {kindFilter === 'all' ? 'All Providers' : providerMeta(kindFilter).label}
                                    </IconLabel>
                                </SelectValue>
                            </SelectTrigger>
                            <SelectContent>
                                <SelectItem value="all">
                                    <IconLabel icon={<BrandIcon brand={kindBrand('all')} />}>All Providers</IconLabel>
                                </SelectItem>
                                {PROVIDERS.map((p) => (
                                    <SelectItem key={p.id} value={p.id}>
                                        <IconLabel icon={<BrandIcon brand={kindBrand(p.id)} />}>{p.label}</IconLabel>
                                    </SelectItem>
                                ))}
                            </SelectContent>
                        </Select>
                        <ViewToggle view={view} onChange={setView} />
                    </div>
                </Toolbar>

                <ListRegion>
                    {filtered.length === 0 ? (
                        <div className="flex flex-col items-center justify-center rounded-xl border bg-card p-12 text-center">
                            <MailIcon className="mb-4 size-10 text-muted-foreground/40" />
                            <h3 className="mb-2 text-xl font-semibold tracking-[-0.01em] text-foreground">
                                {providers.length === 0 ? 'No mail providers connected' : 'No matching mail providers'}
                            </h3>
                            <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground/70">
                                Add an SMTP server or Resend API key and test the connection.
                            </p>
                            {providers.length === 0 && (
                                <Button onClick={openCreate} className="mt-4 h-9 gap-1.5 text-xs font-semibold">
                                    <Plus className="size-3.5" />
                                    Add Mail Provider
                                </Button>
                            )}
                        </div>
                    ) : view === 'list' ? (
                        <DataTable
                            storageKey="mail-providers"
                            head={
                                <>
                                    <Th first>Name</Th>
                                    <Th width={120} className="max-md:hidden">
                                        Provider
                                    </Th>
                                    <Th className="max-lg:hidden">Server</Th>
                                    <Th className="max-lg:hidden">From</Th>
                                    <Th width={130}>Status</Th>
                                    <Th align="right" width={100}>
                                        Actions
                                    </Th>
                                </>
                            }
                            footer={<PaginationFooter pagination={pagination} noun="provider" />}
                        >
                            {pagination.paged.map((item) => {
                                const Icon = providerMeta(item.kind).icon;
                                const status = testState[item.id] ?? savedStatusToTestStatus(item.last_test_status);
                                return (
                                    <Tr key={item.id} onClick={() => openEdit(item)}>
                                        <Td first>
                                            <CellTitle
                                                icon={
                                                    <CellIcon>
                                                        <Icon className="size-4" />
                                                    </CellIcon>
                                                }
                                                title={item.name}
                                                badge={item.is_default && <Chip>Default</Chip>}
                                            />
                                        </Td>
                                        <Td className="max-md:hidden">
                                            <Chip>{item.kind === 'resend' ? 'Resend' : 'SMTP'}</Chip>
                                        </Td>
                                        <Td mono muted className="max-lg:hidden">
                                            {item.kind === 'resend' ? '—' : `${item.smtp_host}:${item.smtp_port}`}
                                        </Td>
                                        <Td muted className="max-lg:hidden">
                                            {item.from_address}
                                        </Td>
                                        <Td>
                                            <TestBadge status={status} />
                                        </Td>
                                        <Td align="right">
                                            <RowActions>
                                                <RowAction
                                                    label={testConnectionLabel(status === 'testing')}
                                                    disabled={status === 'testing'}
                                                    onClick={() => handleTestSaved(item)}
                                                >
                                                    <TestConnectionIcon testing={status === 'testing'} />
                                                </RowAction>
                                                <DropdownMenu>
                                                    <DropdownMenuTrigger
                                                        render={
                                                            <RowAction label="Provider actions">
                                                                <MoreHorizontal className="size-4" />
                                                            </RowAction>
                                                        }
                                                    />
                                                    <DropdownMenuContent align="end">
                                                        <DropdownMenuItem onClick={() => openEdit(item)}>
                                                            Edit
                                                        </DropdownMenuItem>
                                                        <DropdownMenuSeparator />
                                                        <DropdownMenuItem
                                                            variant="destructive"
                                                            onClick={() => setDeleteTarget(item)}
                                                        >
                                                            Delete
                                                        </DropdownMenuItem>
                                                    </DropdownMenuContent>
                                                </DropdownMenu>
                                            </RowActions>
                                        </Td>
                                    </Tr>
                                );
                            })}
                        </DataTable>
                    ) : (
                        <ViewGrid>
                            {filtered.map((item) => {
                                const meta = providerMeta(item.kind);
                                const Icon = meta.icon;
                                const status = testState[item.id] ?? savedStatusToTestStatus(item.last_test_status);
                                return (
                                    <div
                                        key={item.id}
                                        className="flex flex-col justify-between gap-4 rounded-xl border bg-card p-4"
                                    >
                                        <div className="flex items-start justify-between gap-2">
                                            <div className="flex min-w-0 items-center gap-3">
                                                <div
                                                    className={`relative flex size-9 shrink-0 items-center justify-center rounded-lg ${meta.tile}`}
                                                >
                                                    <Icon className="size-4" />
                                                    <span
                                                        title={statusTitle(status)}
                                                        className={`absolute -top-0.5 -right-0.5 size-2.5 rounded-full border-2 border-card ${statusDotClass(status)}`}
                                                    />
                                                </div>
                                                <div className="min-w-0">
                                                    <p className="truncate text-sm font-semibold text-foreground">
                                                        {item.name}
                                                    </p>
                                                    <p className="truncate font-mono text-[11px] text-muted-foreground">
                                                        {item.from_address}
                                                    </p>
                                                </div>
                                            </div>
                                        </div>
                                        <div className="flex items-center justify-between border-t pt-3">
                                            <span className="font-mono text-[10px] text-muted-foreground uppercase">
                                                {item.kind === 'resend'
                                                    ? 'Resend API'
                                                    : `${item.smtp_host}:${item.smtp_port}`}
                                            </span>
                                            <div className="flex items-center gap-1">
                                                <Button
                                                    variant="ghost"
                                                    size="sm"
                                                    onClick={() => handleTestSaved(item)}
                                                    className="h-7 px-2 text-xs"
                                                >
                                                    <RefreshCw className="size-3" />
                                                </Button>
                                                <Button
                                                    variant="ghost"
                                                    size="sm"
                                                    onClick={() => openEdit(item)}
                                                    className="h-7 px-2 text-xs"
                                                >
                                                    Edit
                                                </Button>
                                            </div>
                                        </div>
                                    </div>
                                );
                            })}
                        </ViewGrid>
                    )}
                </ListRegion>
            </div>

            <Sheet open={sheetOpen} onOpenChange={(o) => !o && setSheetOpen(false)}>
                <SheetContent>
                    <SheetHeader>
                        <SheetTitle>{editing ? `Edit ${editing.name}` : 'Connect Mail Provider'}</SheetTitle>
                        <SheetDescription>
                            Configure SMTP credentials or a Resend API key and verify the connection.
                        </SheetDescription>
                    </SheetHeader>

                    <form
                        id="mail-provider-form"
                        onSubmit={handleSubmit}
                        className="flex-1 space-y-4 overflow-y-auto px-6 py-5"
                    >
                        <WizardField label="Provider Type">
                            <div className="grid grid-cols-2 gap-2">
                                {PROVIDERS.map((p) => {
                                    const Icon = p.icon;
                                    const selected = data.kind === p.id;
                                    return (
                                        <button
                                            key={p.id}
                                            type="button"
                                            onClick={() => setData('kind', p.id)}
                                            className={`flex items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition-colors ${
                                                selected
                                                    ? 'border-primary/40 bg-primary/10 text-foreground'
                                                    : 'border-border/60 text-muted-foreground hover:border-border'
                                            }`}
                                        >
                                            <Icon className="size-4 shrink-0" />
                                            <span className="text-xs font-medium">{p.label}</span>
                                        </button>
                                    );
                                })}
                            </div>
                        </WizardField>

                        <WizardField label="Name" required>
                            <input
                                required
                                placeholder="Production SMTP"
                                value={data.name}
                                onChange={(e) => setData('name', e.target.value)}
                                className={INPUT_CLS}
                            />
                        </WizardField>

                        {data.kind === 'smtp' ? (
                            <>
                                <div className="grid grid-cols-3 gap-3">
                                    <div className="col-span-2">
                                        <WizardField label="SMTP Host" required>
                                            <input
                                                required
                                                placeholder="smtp.gmail.com"
                                                value={data.smtp_host}
                                                onChange={(e) => setData('smtp_host', e.target.value)}
                                                className={`${INPUT_CLS} font-mono`}
                                            />
                                        </WizardField>
                                    </div>
                                    <WizardField label="Port" required>
                                        <input
                                            type="number"
                                            required
                                            placeholder="587"
                                            value={data.smtp_port}
                                            onChange={(e) => setData('smtp_port', e.target.value)}
                                            className={`${INPUT_CLS} font-mono`}
                                        />
                                    </WizardField>
                                </div>

                                <div className="grid grid-cols-2 gap-3">
                                    <WizardField label="Encryption">
                                        <Select
                                            value={data.encryption}
                                            onValueChange={(v) => v && setData('encryption', v)}
                                        >
                                            <SelectTrigger className="w-full">
                                                <SelectValue />
                                            </SelectTrigger>
                                            <SelectContent>
                                                <SelectItem value="starttls">STARTTLS (587)</SelectItem>
                                                <SelectItem value="tls">SSL / TLS (465)</SelectItem>
                                                <SelectItem value="none">None (25 / 1025)</SelectItem>
                                            </SelectContent>
                                        </Select>
                                    </WizardField>
                                    <WizardField label="Username" optional>
                                        <input
                                            placeholder="apikey / user@domain.com"
                                            value={data.username}
                                            onChange={(e) => setData('username', e.target.value)}
                                            className={INPUT_CLS}
                                        />
                                    </WizardField>
                                </div>

                                <WizardField label={editing ? 'New Password (blank to keep)' : 'Password'} optional>
                                    <div className="relative">
                                        <input
                                            type={showSecret ? 'text' : 'password'}
                                            autoComplete="new-password"
                                            placeholder="••••••••"
                                            value={data.password}
                                            onChange={(e) => setData('password', e.target.value)}
                                            className={`${INPUT_CLS} pr-9`}
                                        />
                                        <button
                                            type="button"
                                            onClick={() => setShowSecret((s) => !s)}
                                            className="absolute top-1/2 right-2.5 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                                        >
                                            {showSecret ? (
                                                <EyeOff className="size-3.5" />
                                            ) : (
                                                <Eye className="size-3.5" />
                                            )}
                                        </button>
                                    </div>
                                </WizardField>
                            </>
                        ) : (
                            <WizardField
                                label={editing ? 'New Resend API Key (blank to keep)' : 'Resend API Key'}
                                required={!editing}
                            >
                                <div className="relative">
                                    <input
                                        type={showSecret ? 'text' : 'password'}
                                        required={!editing}
                                        placeholder="re_..."
                                        value={data.api_key}
                                        onChange={(e) => setData('api_key', e.target.value)}
                                        className={`${INPUT_CLS} pr-9 font-mono`}
                                    />
                                    <button
                                        type="button"
                                        onClick={() => setShowSecret((s) => !s)}
                                        className="absolute top-1/2 right-2.5 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                                    >
                                        {showSecret ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                                    </button>
                                </div>
                            </WizardField>
                        )}

                        <div className="grid grid-cols-2 gap-3">
                            <WizardField label="From Address" required>
                                <input
                                    type="email"
                                    required
                                    placeholder="alerts@example.com"
                                    value={data.from_address}
                                    onChange={(e) => setData('from_address', e.target.value)}
                                    className={INPUT_CLS}
                                />
                            </WizardField>
                            <WizardField label="From Name" optional>
                                <input
                                    placeholder="OpenOxide Alerts"
                                    value={data.from_name}
                                    onChange={(e) => setData('from_name', e.target.value)}
                                    className={INPUT_CLS}
                                />
                            </WizardField>
                        </div>

                        <WizardField label="Default Alert Recipients" optional>
                            <input
                                placeholder="ops@example.com, dev@example.com"
                                value={data.to_addresses}
                                onChange={(e) => setData('to_addresses', e.target.value)}
                                className={INPUT_CLS}
                            />
                        </WizardField>

                        <label
                            onClick={() => setData('is_default', !data.is_default)}
                            className="flex cursor-pointer items-center gap-2.5 text-xs text-foreground select-none"
                        >
                            <Checkbox checked={data.is_default} onCheckedChange={(v) => setData('is_default', v)} />
                            Set as default mail provider
                        </label>

                        {modalTestResult && (
                            <div
                                className={`flex items-start gap-2 rounded-lg border px-3 py-2 text-xs ${
                                    modalTestResult.ok
                                        ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
                                        : 'border-rose-500/30 bg-rose-500/10 text-rose-700 dark:text-rose-400'
                                }`}
                            >
                                {modalTestResult.ok ? (
                                    <Check className="mt-0.5 size-3.5 shrink-0" />
                                ) : (
                                    <X className="mt-0.5 size-3.5 shrink-0" />
                                )}
                                <span>{modalTestResult.message}</span>
                            </div>
                        )}
                    </form>

                    <FormErrors errors={errors} />
                    <SheetFooter className="justify-between">
                        <TestConnectionButton testing={modalTestHttp.processing} onClick={handleTestInSheet} />
                        <Button
                            type="submit"
                            form="mail-provider-form"
                            disabled={processing || !data.name.trim() || !data.from_address.trim()}
                        >
                            {editing ? 'Save Changes' : 'Create'}
                        </Button>
                    </SheetFooter>
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                title={`Delete "${deleteTarget?.name}"?`}
                description="This mail provider will be removed permanently."
                confirmLabel="Delete"
                onConfirm={() => {
                    if (!deleteTarget) return;
                    router.delete(`/mail-providers/${deleteTarget.id}`, {
                        preserveScroll: true,
                        onSuccess: () => setDeleteTarget(null),
                    });
                }}
            />
        </>
    );
}
