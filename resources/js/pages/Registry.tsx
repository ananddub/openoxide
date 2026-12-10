import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { Eye, EyeOff, Loader2, MoreHorizontal, Package, Plus, Search, Server } from 'lucide-react';
import { type FormEvent, useMemo, useState } from 'react';
import { toast } from '../lib/toast';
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
import { FormErrors } from '../components/shared/FormErrors';
import { WizardField } from '../components/shared/StepTimeline';
import { Button } from '../components/ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../components/ui/dropdown';
import { SearchSelect } from '../components/ui/search-select';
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

interface RegistryItem {
    id: number;
    server_id?: number | null;
    name: string;
    registry_url: string;
    username: string;
    last_test_status?: string | null;
    last_tested_at?: string | null;
}

interface ServerOption {
    id: number;
    name: string;
    is_local: boolean | null;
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
                        aria-label="Registry actions"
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
                    Edit Registry
                </DropdownMenuItem>
                <DropdownMenuSeparator />
                <DropdownMenuItem variant="destructive" className="gap-2" onClick={onDelete}>
                    Delete Registry
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}

export default function Registry({ registries, servers }: { registries: RegistryItem[]; servers: ServerOption[] }) {
    const [search, setSearch] = useState('');
    const [serverFilter, setServerFilter] = useState('all');
    const [testFilter, setTestFilter] = useState('all');
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<RegistryItem | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<RegistryItem | null>(null);
    const [showPassword, setShowPassword] = useState(false);
    const [cardTestStatus, setCardTestStatus] = useState<Record<number, TestStatus>>({});
    const [formTestStatus, setFormTestStatus] = useState<TestStatus>(undefined);

    const { data, setData, processing, reset, errors, clearErrors, transform, post, patch } = useForm({
        name: '',
        registry_url: '',
        username: '',
        password: '',
        server_id: '',
    });

    const testHttp = useHttp<{
        registry_url: string;
        username: string;
        password: string;
    }>({
        registry_url: '',
        username: '',
        password: '',
    });

    const cardTestHttp = useHttp<Record<string, never>>({});

    const serverMap = useMemo(() => {
        const m = new Map<number, string>();
        for (const s of servers) m.set(s.id, s.name);
        return m;
    }, [servers]);

    const host = servers.find((s) => s.is_local);
    const hostId = host ? String(host.id) : '';

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return registries.filter(
            (r) =>
                (serverFilter === 'all' || String(r.server_id ?? hostId) === serverFilter) &&
                (testFilter === 'all' || testOutcome(r.last_test_status) === testFilter) &&
                (r.name.toLowerCase().includes(q) ||
                    r.registry_url.toLowerCase().includes(q) ||
                    r.username.toLowerCase().includes(q)),
        );
    }, [registries, hostId, search, serverFilter, testFilter]);

    const pagination = usePagination(filtered, 'registries');

    const openCreate = () => {
        setEditing(null);
        reset();
        clearErrors();
        setData({
            name: '',
            registry_url: '',
            username: '',
            password: '',
            server_id: hostId,
        });
        setShowPassword(false);
        setFormTestStatus(undefined);
        setSheetOpen(true);
    };

    const openEdit = (r: RegistryItem) => {
        setEditing(r);
        clearErrors();
        setData({
            name: r.name,
            registry_url: r.registry_url,
            username: r.username,
            password: '',
            server_id: r.server_id ? String(r.server_id) : hostId,
        });
        setShowPassword(false);
        setFormTestStatus(undefined);
        setSheetOpen(true);
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        transform((form) => ({ ...form, server_id: form.server_id ? Number(form.server_id) : null }));
        const options = {
            preserveScroll: true,
            onSuccess: () => {
                reset();
                setEditing(null);
                setSheetOpen(false);
            },
        };
        if (editing) {
            patch(`/registries/${editing.id}`, options);
        } else {
            post('/registries', options);
        }
    };

    const testFormConnection = () => {
        if (!data.registry_url.trim() || !data.username.trim() || !data.password.trim()) {
            toast.error('Registry URL, Username, and Password are required to test.');
            return;
        }
        setFormTestStatus('testing');
        testHttp.setData({
            registry_url: data.registry_url,
            username: data.username,
            password: data.password,
        });
        void testHttp.post(
            '/registries/test',
            connectionTestFeedback({
                successMessage: 'Registry authentication test passed!',
                failureMessage: 'Registry connection test failed.',
                fixedSuccessMessage: true,
                onResult: ({ ok }) => setFormTestStatus(ok ? 'success' : 'failed'),
            }),
        );
    };

    const testSavedRegistry = (r: RegistryItem) => {
        setCardTestStatus((prev) => ({ ...prev, [r.id]: 'testing' }));
        void cardTestHttp.post(
            `/registries/${r.id}/test`,
            connectionTestFeedback({
                successMessage: 'Registry connection test passed',
                failureMessage: 'Registry connection test failed.',
                fixedSuccessMessage: true,
                onResult: ({ ok }) => setCardTestStatus((prev) => ({ ...prev, [r.id]: ok ? 'success' : 'failed' })),
            }),
        );
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        router.delete(`/registries/${deleteTarget.id}`, {
            onFinish: () => setDeleteTarget(null),
        });
    };

    const formReady =
        !!data.name.trim() &&
        !!data.registry_url.trim() &&
        !!data.username.trim() &&
        (!!editing || !!data.password.trim());

    return (
        <>
            <Head title="Registries" />
            <SectionHeader
                title="Registries"
                description="Container registries for pushing and pulling service images."
                action={
                    <Button onClick={openCreate} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        New Registry
                    </Button>
                }
            />

            <Toolbar action={<ViewToggle view={view} onChange={setView} />}>
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search Registries" />
                <SearchSelect
                    variant="toolbar"
                    aria-label="Filter by server"
                    searchPlaceholder="Search servers…"
                    active={serverFilter !== 'all'}
                    value={serverFilter}
                    onValueChange={setServerFilter}
                    options={[
                        { value: 'all', label: 'All servers' },
                        ...servers.map((s) => ({ value: String(s.id), label: s.name })),
                    ]}
                />
                <FilterMenu
                    title="Connection test"
                    value={testFilter}
                    onChange={setTestFilter}
                    options={TEST_OPTIONS}
                />
                {(search || serverFilter !== 'all' || testFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setServerFilter('all');
                            setTestFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {registries.length === 0 ? (
                    <div className="flex flex-col items-center justify-center rounded-xl border bg-card p-12 text-center">
                        <Package className="mb-4 size-10 text-muted-foreground/40" />
                        <h3 className="mb-2 text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No registries yet
                        </h3>
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground/70">
                            Connect Docker Hub, GitHub Container Registry (GHCR), or a private OCI registry.
                        </p>
                        <Button onClick={openCreate} className="mt-4 h-9 gap-1.5 text-xs font-semibold">
                            <Plus className="size-3.5" />
                            New Registry
                        </Button>
                    </div>
                ) : filtered.length === 0 ? (
                    <div className="flex flex-col items-center justify-center gap-3 rounded-xl border bg-card p-12 text-center">
                        <Search className="size-10 text-muted-foreground/40" />
                        <h3 className="text-xl font-semibold tracking-[-0.01em] text-foreground">
                            No matching registries found
                        </h3>
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground/70">
                            Try adjusting your search or filters.
                        </p>
                        <Button
                            variant="ghost"
                            onClick={() => {
                                setSearch('');
                                setServerFilter('all');
                                setTestFilter('all');
                            }}
                            className="mt-2 text-xs font-semibold text-primary"
                        >
                            Clear All Filters
                        </Button>
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((r) => {
                            const status = cardTestStatus[r.id] ?? savedStatusToTestStatus(r.last_test_status);
                            const serverLabel = r.server_id
                                ? serverMap.get(r.server_id) || `Server #${r.server_id}`
                                : 'Host';
                            return (
                                <div
                                    key={r.id}
                                    className="group flex min-h-[88px] flex-col justify-between gap-3 rounded-lg border bg-card p-4 transition-colors hover:bg-accent/30"
                                >
                                    <div className="flex min-w-0 items-start gap-3">
                                        <div className="relative shrink-0">
                                            <div className="flex size-9 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                                <Package className="size-4" />
                                            </div>
                                            <span
                                                aria-hidden
                                                className={`absolute -right-0.5 -bottom-0.5 size-2.5 rounded-full border-2 border-background ${statusDotClass(status)}`}
                                            />
                                        </div>
                                        <div className="min-w-0 flex-1">
                                            <span className="block truncate text-sm font-medium text-foreground">
                                                {r.name}
                                            </span>
                                            <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
                                                {r.registry_url} · {r.username}
                                            </p>
                                        </div>
                                    </div>

                                    <div className="flex items-center justify-between gap-2">
                                        <span className="shrink-0 rounded bg-muted/50 px-1.5 py-0.5 font-mono text-[10px] font-medium text-muted-foreground">
                                            {serverLabel}
                                        </span>
                                        <div className="flex shrink-0 items-center gap-1">
                                            <TestButton status={status} onTest={() => testSavedRegistry(r)} />
                                            <KebabMenu
                                                onTest={() => testSavedRegistry(r)}
                                                onEdit={() => openEdit(r)}
                                                onDelete={() => setDeleteTarget(r)}
                                            />
                                        </div>
                                    </div>
                                </div>
                            );
                        })}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="registries"
                        head={
                            <>
                                <Th first>Name</Th>
                                <Th className="max-lg:hidden">Username</Th>
                                <Th width={160} className="max-md:hidden">
                                    Server
                                </Th>
                                <Th width={140}>Status</Th>
                                <Th align="right" width={100}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="registry" plural="registries" />}
                    >
                        {pagination.paged.map((r) => {
                            const status = cardTestStatus[r.id] ?? savedStatusToTestStatus(r.last_test_status);
                            return (
                                <Tr key={r.id} onClick={() => openEdit(r)}>
                                    <Td first>
                                        <CellTitle
                                            icon={
                                                <CellIcon>
                                                    <Package className="size-4" />
                                                </CellIcon>
                                            }
                                            title={r.name}
                                            subtitle={r.registry_url}
                                            mono
                                        />
                                    </Td>
                                    <Td mono muted className="max-lg:hidden">
                                        {r.username}
                                    </Td>
                                    <Td muted className="max-md:hidden">
                                        {r.server_id ? serverMap.get(r.server_id) || `Server #${r.server_id}` : 'Host'}
                                    </Td>
                                    <Td>
                                        <TestBadge status={status} />
                                    </Td>
                                    <Td align="right">
                                        <RowActions>
                                            <RowAction
                                                label={testConnectionLabel(status === 'testing')}
                                                disabled={status === 'testing'}
                                                onClick={() => testSavedRegistry(r)}
                                            >
                                                <TestConnectionIcon testing={status === 'testing'} />
                                            </RowAction>
                                            <KebabMenu
                                                onTest={() => testSavedRegistry(r)}
                                                onEdit={() => openEdit(r)}
                                                onDelete={() => setDeleteTarget(r)}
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
                        <SheetTitle>{editing ? 'Edit Registry' : 'New Registry'}</SheetTitle>
                        <SheetDescription>
                            Container registries for pushing and pulling service images.
                        </SheetDescription>
                    </SheetHeader>

                    <form
                        id="registry-sheet-form"
                        onSubmit={submit}
                        autoComplete="off"
                        className="flex min-h-0 flex-1 flex-col"
                    >
                        <div className="flex-1 overflow-y-auto px-6 py-6">
                            <div className="flex flex-col gap-5">
                                <WizardField label="Name" htmlFor="reg-name" required>
                                    <input
                                        id="reg-name"
                                        name="registry_name"
                                        type="text"
                                        autoComplete="off"
                                        value={data.name}
                                        onChange={(e) => setData('name', e.target.value)}
                                        placeholder="Production GHCR"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground focus:border-ring focus:outline-none"
                                        required
                                        autoFocus
                                    />
                                </WizardField>

                                <WizardField
                                    label="Image Prefix (URL)"
                                    htmlFor="reg-url"
                                    required
                                    hint={
                                        <>
                                            Examples: <code className="font-mono text-foreground">ghcr.io/my-org</code>,{' '}
                                            <code className="font-mono text-foreground">docker.io/my-user</code>
                                        </>
                                    }
                                >
                                    <input
                                        id="reg-url"
                                        name="registry_url"
                                        type="text"
                                        autoComplete="off"
                                        value={data.registry_url}
                                        onChange={(e) => setData('registry_url', e.target.value)}
                                        placeholder="ghcr.io/my-org"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                        required
                                    />
                                </WizardField>

                                <WizardField label="Username" htmlFor="reg-user" required>
                                    <input
                                        id="reg-user"
                                        name="registry_username"
                                        type="text"
                                        autoComplete="off"
                                        value={data.username}
                                        onChange={(e) => setData('username', e.target.value)}
                                        placeholder="octocat"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                        required
                                    />
                                </WizardField>

                                <WizardField
                                    label="Password / Token"
                                    htmlFor="reg-pass"
                                    required={!editing}
                                    optional={!!editing}
                                    hint={editing ? 'Leave blank to keep the existing encrypted password.' : undefined}
                                >
                                    <div className="relative flex w-full items-center">
                                        <input
                                            id="reg-pass"
                                            name="registry_password"
                                            type={showPassword ? 'text' : 'password'}
                                            autoComplete="new-password"
                                            value={data.password}
                                            onChange={(e) => setData('password', e.target.value)}
                                            placeholder="Personal access token or password"
                                            className="h-9 w-full rounded-md border border-input bg-card pr-10 pl-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                            required={!editing}
                                        />
                                        <button
                                            type="button"
                                            aria-label={showPassword ? 'Hide password' : 'Show password'}
                                            onClick={() => setShowPassword((v) => !v)}
                                            className="absolute right-2 flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted/50 hover:text-foreground"
                                        >
                                            {showPassword ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                                        </button>
                                    </div>
                                </WizardField>

                                <WizardField
                                    label="Server"
                                    optional
                                    hint="Where `docker login` is configured — the Host or a specific remote server."
                                >
                                    <SearchSelect
                                        aria-label="Server"
                                        searchPlaceholder="Search servers…"
                                        value={data.server_id}
                                        onValueChange={(v) => setData('server_id', v)}
                                        options={servers.map((s) => ({
                                            value: String(s.id),
                                            label: s.name,
                                            icon: <Server className="size-4 shrink-0 text-muted-foreground" />,
                                        }))}
                                    />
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
                            <Button type="submit" form="registry-sheet-form" disabled={processing || !formReady}>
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
                title="Delete Registry"
                description={
                    deleteTarget ? `Delete registry "${deleteTarget.name}" (${deleteTarget.registry_url})?` : ''
                }
                confirmLabel="Delete"
                onConfirm={confirmDelete}
            />
        </>
    );
}
