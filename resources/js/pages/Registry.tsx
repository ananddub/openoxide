import { RowMenu } from '../components/ListKit';
import { Head, router, useForm, useHttp } from '@inertiajs/react';
import { Globe, Loader2, MoreVertical, Package, Pencil, Plus, Search, Server } from 'lucide-react';
import { type FormEvent, useMemo, useState } from 'react';
import { toast } from '../lib/toast';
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
    TestStatusLabel,
    ViewToggle,
    useViewMode,
    FilterMenu,
    ClearFilters,
    TEST_OPTIONS,
    testOutcome,
} from '../components/ListKit';
import { RegistryIcon } from '../components/shared/RegistryIcon';
import { ServerRef, serverOption } from '../components/shared/ResourceIcons';
import { FormErrors } from '../components/shared/FormErrors';
import { Advanced, Field, FieldRow, INPUT_CLS, SecretInput } from '../components/shared/FormKit';
import { cn } from '../lib/utils';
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
    TestBadge,
} from '../components/ui/table';
import { connectionTestFeedback, savedStatusToTestStatus, type TestStatus } from '../lib/connectionTest';
import {
    TestConnectionButton,
    TestConnectionIcon,
    testConnectionLabel,
} from '../components/shared/TestConnectionButton';
import { allOption, iconOption } from '../components/shared/OptionIcons';

interface RegistryItem {
    id: number;
    server_id?: number | null;
    name: string;
    registry_url: string;
    username: string;
    last_test_status?: string | null;
    last_tested_at?: string | null;
    created_at?: string;
    updated_at?: string;
}

interface ServerOption {
    id: number;
    name: string;
    is_local: boolean | null;
    os_info?: string | null;
}

const PANEL = 'panel';

const serverId = (value: string) => (value && value !== PANEL ? Number(value) : null);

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
                        <MoreVertical className="size-4" />
                    </Button>
                }
            />
            <DropdownMenuContent align="end" className="w-44">
                <DropdownMenuItem className="gap-2" onClick={onEdit}>
                    <Pencil className="size-3.5" /> Edit Registry
                </DropdownMenuItem>
                <DropdownMenuItem className="gap-2" onClick={onTest}>
                    <TestConnectionIcon testing={false} /> Test connection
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
    const [view, setView] = useViewMode('registry', 'grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<RegistryItem | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<RegistryItem | null>(null);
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
        id: number | null;
        server_id: number | null;
        registry_url: string;
        username: string;
        password: string;
    }>({
        id: null,
        server_id: null,
        registry_url: '',
        username: '',
        password: '',
    });

    const cardTestHttp = useHttp<Record<string, never>>({});

    const serverMap = useMemo(() => {
        const m = new Map<number, ServerOption>();
        for (const s of servers) m.set(s.id, s);
        return m;
    }, [servers]);

    const host = servers.find((s) => s.is_local);
    const hostId = host ? String(host.id) : '';

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return registries.filter(
            (r) =>
                (serverFilter === 'all' || String(r.server_id) === serverFilter) &&
                (testFilter === 'all' || testOutcome(r.last_test_status) === testFilter) &&
                (r.name.toLowerCase().includes(q) ||
                    r.registry_url.toLowerCase().includes(q) ||
                    r.username.toLowerCase().includes(q)),
        );
    }, [registries, search, serverFilter, testFilter]);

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
            server_id: hostId || PANEL,
        });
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
            server_id: r.server_id ? String(r.server_id) : PANEL,
        });
        setFormTestStatus(undefined);
        setSheetOpen(true);
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        transform((form) => ({
            ...form,
            server_id: serverId(form.server_id),
        }));
        const options = {
            preserveScroll: true,
            onSuccess: () => {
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
        if (!data.registry_url.trim() || !data.username.trim() || (!editing && !data.password.trim())) {
            toast.error('Registry URL, Username, and Password are required to test.');
            return;
        }
        setFormTestStatus('testing');
        testHttp.setData({
            id: editing?.id ?? null,
            server_id: serverId(data.server_id),
            registry_url: data.registry_url,
            username: data.username,
            password: data.password,
        });
        void testHttp.post(
            '/registries/test',
            connectionTestFeedback({
                successMessage: 'Registry authentication test passed!',
                failureMessage: 'Registry connection test failed.',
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
                onResult: ({ ok }) =>
                    setCardTestStatus((prev) => ({
                        ...prev,
                        [r.id]: ok ? 'success' : 'failed',
                    })),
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
                description="Container registries your services pull their images from."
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
                    searchable
                    variant="toolbar"
                    aria-label="Filter by server"
                    searchPlaceholder="Search servers…"
                    active={serverFilter !== 'all'}
                    value={serverFilter}
                    onValueChange={setServerFilter}
                    options={[allOption('all', 'All servers', Server), ...servers.map(serverOption)]}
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
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground">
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
                        <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground">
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
                                ? (serverMap.get(r.server_id)?.name ?? `Server #${r.server_id}`)
                                : 'Panel';
                            return (
                                <ViewCard key={r.id}>
                                    <CardHeader
                                        icon={
                                            <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                                <RegistryIcon url={r.registry_url} className="size-5" />
                                            </div>
                                        }
                                        title={r.name}
                                        subtitle={r.username}
                                    >
                                        <div className="flex shrink-0 items-center gap-1">
                                            <KebabMenu
                                                onTest={() => testSavedRegistry(r)}
                                                onEdit={() => openEdit(r)}
                                                onDelete={() => setDeleteTarget(r)}
                                            />
                                        </div>
                                    </CardHeader>
                                    <CardBody className="font-mono">{r.registry_url}</CardBody>
                                    <CardFooter at={r.updated_at ?? r.created_at}>
                                        <TestStatusLabel status={status} />
                                        <span className="min-w-0 truncate" title={serverLabel}>
                                            · {serverLabel}
                                        </span>
                                    </CardFooter>
                                </ViewCard>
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
                                <Th align="right" width={64}>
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
                                                    <RegistryIcon url={r.registry_url} />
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
                                        {r.server_id ? (
                                            <ServerRef server={serverMap.get(r.server_id) ?? null}>
                                                {serverMap.get(r.server_id)?.name ?? `Server #${r.server_id}`}
                                            </ServerRef>
                                        ) : (
                                            'Panel'
                                        )}
                                    </Td>
                                    <Td>
                                        <TestBadge status={status} />
                                    </Td>
                                    <Td align="right">
                                        <RowMenu
                                            label="Registry"
                                            onEdit={() => openEdit(r)}
                                            onDelete={() => setDeleteTarget(r)}
                                        >
                                            <DropdownMenuItem
                                                disabled={status === 'testing'}
                                                onClick={() => testSavedRegistry(r)}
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
                        <SheetTitle>{editing ? 'Edit Registry' : 'New Registry'}</SheetTitle>
                        <SheetDescription>Container registries your services pull their images from.</SheetDescription>
                    </SheetHeader>

                    <form
                        id="registry-sheet-form"
                        onSubmit={submit}
                        autoComplete="off"
                        className="flex min-h-0 flex-1 flex-col"
                    >
                        <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                            <FieldRow>
                                <Field label="Name">
                                    <input
                                        name="registry_name"
                                        autoComplete="off"
                                        value={data.name}
                                        onChange={(e) => setData('name', e.target.value)}
                                        placeholder="Production GHCR"
                                        className={INPUT_CLS}
                                        required
                                        autoFocus
                                    />
                                </Field>
                                <Field label="Username">
                                    <input
                                        name="registry_username"
                                        autoComplete="off"
                                        value={data.username}
                                        onChange={(e) => setData('username', e.target.value)}
                                        placeholder="octocat"
                                        className={cn(INPUT_CLS, 'font-mono')}
                                        required
                                    />
                                </Field>
                            </FieldRow>
                            <Field
                                label="Image Prefix (URL)"
                                hint={
                                    <>
                                        Examples: <code className="font-mono text-foreground">ghcr.io/my-org</code>,{' '}
                                        <code className="font-mono text-foreground">docker.io/my-user</code>
                                    </>
                                }
                            >
                                <input
                                    name="registry_url"
                                    autoComplete="off"
                                    value={data.registry_url}
                                    onChange={(e) => setData('registry_url', e.target.value)}
                                    placeholder="ghcr.io/my-org"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                    required
                                />
                            </Field>
                            <Field
                                label="Password / Token"
                                optional={!!editing}
                                hint={editing ? 'Leave blank to keep the existing encrypted password.' : undefined}
                            >
                                <SecretInput
                                    name="registry_password"
                                    label="password"
                                    value={data.password}
                                    onChange={(value) => setData('password', value)}
                                    placeholder="Personal access token or password"
                                    required={!editing}
                                />
                            </Field>
                            <Advanced key={editing?.id ?? 'new'} defaultOpen={!!editing && !!editing.server_id}>
                                <Field
                                    label="Test from"
                                    hint="Connection tests run `docker login` on this server, or check over HTTP from the panel. Deployments always sign in on the server the service runs on."
                                >
                                    <SearchSelect
                                        aria-label="Test from"
                                        searchPlaceholder="Search servers…"
                                        value={data.server_id}
                                        onValueChange={(v) => setData('server_id', v)}
                                        searchable
                                        options={[
                                            iconOption(PANEL, 'Panel (HTTP check)', Globe),
                                            ...servers.map(serverOption),
                                        ]}
                                    />
                                </Field>
                            </Advanced>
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
