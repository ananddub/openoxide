import { Head, router, useHttp } from '@inertiajs/react';
import { Bell, Filter, MoreHorizontal, Pencil, Plus, Trash2 } from 'lucide-react';
import { useMemo, useState } from 'react';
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
import { Button } from '../components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '../components/ui/dropdown';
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
    Chip,
    TestBadge,
} from '../components/ui/table';
import { NotificationChannelSheet } from '../components/notifications/NotificationChannelSheet';
import {
    type NotificationChannelItem,
    PROVIDERS,
    ProviderIcon,
    providerMeta,
} from '../components/notifications/providers';
import { connectionTestFeedback, savedStatusToTestStatus, type TestStatus } from '../lib/connectionTest';
import { TestConnectionIcon } from '../components/shared/TestConnectionButton';

export default function Notifications({ channels }: { channels: NotificationChannelItem[] }) {
    const [view, setView] = useState<'list' | 'grid'>('list');
    const [search, setSearch] = useState('');
    const [providerFilter, setProviderFilter] = useState<string>('all');
    const [testFilter, setTestFilter] = useState('all');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<NotificationChannelItem | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<NotificationChannelItem | null>(null);
    const [testState, setTestState] = useState<Record<number, TestStatus>>({});

    const testHttp = useHttp();

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return channels.filter((c) => {
            if (testFilter !== 'all' && testOutcome(c.last_test_status) !== testFilter) return false;
            if (providerFilter !== 'all' && c.kind !== providerFilter) return false;
            if (!q) return true;
            return (
                c.name.toLowerCase().includes(q) ||
                c.summary.toLowerCase().includes(q) ||
                c.kind.toLowerCase().includes(q)
            );
        });
    }, [channels, search, providerFilter, testFilter]);

    const pagination = usePagination(filtered, 'notification-channels');

    const openCreate = () => {
        setEditing(null);
        setSheetOpen(true);
    };

    const openEdit = (item: NotificationChannelItem) => {
        setEditing(item);
        setSheetOpen(true);
    };

    const handleTestSaved = (item: NotificationChannelItem) => {
        setTestState((prev) => ({ ...prev, [item.id]: 'testing' }));
        void testHttp.post(
            `/notification-channels/${item.id}/test`,
            connectionTestFeedback({
                successMessage: `Test sent to ${item.name}`,
                failureMessage: `Test to ${item.name} failed`,
                requestErrorMessage: `Test to ${item.name} failed`,
                onResult: ({ ok }) => setTestState((prev) => ({ ...prev, [item.id]: ok ? 'success' : 'failed' })),
                afterToast: () => router.reload({ only: ['channels'] }),
            }),
        );
    };

    return (
        <>
            <Head title="Notifications" />
            <SectionHeader
                title="Notifications"
                description="Send deployment, backup, schedule, certificate and server alerts to Slack, Telegram, Discord, email, and more."
                action={
                    <Button onClick={openCreate} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        New channel
                    </Button>
                }
            />

            <Toolbar
                action={
                    <>
                        <ToolbarMenu
                            icon={Filter}
                            title="Provider"
                            active={providerFilter !== 'all'}
                            label={providerFilter === 'all' ? 'All Providers' : providerMeta(providerFilter).label}
                            value={providerFilter}
                            onChange={setProviderFilter}
                            options={[
                                { value: 'all', label: 'All Providers' },
                                ...PROVIDERS.map((p) => ({ value: p.id, label: p.label })),
                            ]}
                        />
                        <ViewToggle view={view} onChange={setView} />
                    </>
                }
            >
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search channels…" />
                <FilterMenu
                    title="Connection test"
                    value={testFilter}
                    onChange={setTestFilter}
                    options={TEST_OPTIONS}
                />
                {(search || providerFilter !== 'all' || testFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setProviderFilter('all');
                            setTestFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <div className="flex flex-col items-center justify-center rounded-xl border bg-card px-6 py-20 text-center">
                        <div className="mb-3 flex size-10 items-center justify-center rounded-full bg-muted/60">
                            <Bell className="size-5 text-muted-foreground" />
                        </div>
                        <h3 className="text-sm font-semibold text-foreground">
                            {channels.length === 0 ? 'No notification channels' : 'No matching channels'}
                        </h3>
                        <p className="mt-1 max-w-sm text-xs text-muted-foreground">
                            Connect Slack, Telegram, Discord, email, or any webhook to receive alerts.
                        </p>
                        {channels.length === 0 && (
                            <Button onClick={openCreate} className="mt-4 h-9 gap-1.5">
                                <Plus className="size-3.5" />
                                Add notification channel
                            </Button>
                        )}
                    </div>
                ) : view === 'list' ? (
                    <DataTable
                        storageKey="notification-channels"
                        head={
                            <>
                                <Th first>Channel</Th>
                                <Th width={180} className="max-md:hidden">
                                    Provider
                                </Th>
                                <Th width={140}>Status</Th>
                                <Th align="right" width={80}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="channel" />}
                    >
                        {pagination.paged.map((channel) => {
                            const meta = providerMeta(channel.kind);
                            const status = testState[channel.id] ?? savedStatusToTestStatus(channel.last_test_status);
                            return (
                                <Tr key={channel.id} onClick={() => openEdit(channel)}>
                                    <Td first>
                                        <CellTitle
                                            icon={
                                                <CellIcon>
                                                    <ProviderIcon kind={channel.kind} />
                                                </CellIcon>
                                            }
                                            title={channel.name}
                                            subtitle={channel.summary}
                                            mono
                                        />
                                    </Td>
                                    <Td className="max-md:hidden">
                                        <Chip>{meta.label}</Chip>
                                    </Td>
                                    <Td>
                                        <TestBadge status={status} />
                                    </Td>
                                    <Td align="right">
                                        <RowActions>
                                            <ChannelMenu
                                                testing={status === 'testing'}
                                                onTest={() => handleTestSaved(channel)}
                                                onEdit={() => openEdit(channel)}
                                                onDelete={() => setDeleteTarget(channel)}
                                            />
                                        </RowActions>
                                    </Td>
                                </Tr>
                            );
                        })}
                    </DataTable>
                ) : (
                    <ViewGrid>
                        {filtered.map((channel) => {
                            const meta = providerMeta(channel.kind);
                            const status = testState[channel.id] ?? savedStatusToTestStatus(channel.last_test_status);
                            const testing = status === 'testing';
                            return (
                                <div
                                    key={channel.id}
                                    className="flex flex-col justify-between gap-3 rounded-xl border bg-card p-4 transition-colors hover:border-foreground/20"
                                >
                                    <div className="flex items-start justify-between gap-2">
                                        <div className="flex min-w-0 items-center gap-3">
                                            <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border/60 bg-background text-muted-foreground">
                                                <ProviderIcon kind={channel.kind} />
                                            </span>
                                            <div className="min-w-0">
                                                <p className="truncate text-sm font-medium text-foreground">
                                                    {channel.name}
                                                </p>
                                                <p className="truncate font-mono text-xs text-muted-foreground">
                                                    {channel.summary}
                                                </p>
                                            </div>
                                        </div>
                                        <ChannelMenu
                                            testing={testing}
                                            onTest={() => handleTestSaved(channel)}
                                            onEdit={() => openEdit(channel)}
                                            onDelete={() => setDeleteTarget(channel)}
                                        />
                                    </div>
                                    <div className="flex flex-wrap items-center gap-1.5 border-t border-border/60 pt-2.5">
                                        <span className="rounded-md bg-foreground/[0.05] px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                                            {meta.label}
                                        </span>
                                        {status === 'success' && (
                                            <span className="rounded-md bg-emerald-500/10 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:text-emerald-400">
                                                Connected
                                            </span>
                                        )}
                                        {status === 'failed' && (
                                            <span className="rounded-md bg-rose-500/10 px-1.5 py-0.5 text-[10px] font-medium text-rose-700 dark:text-rose-400">
                                                Last test failed
                                            </span>
                                        )}
                                    </div>
                                </div>
                            );
                        })}
                    </ViewGrid>
                )}
            </ListRegion>

            {sheetOpen && (
                <NotificationChannelSheet open={sheetOpen} editing={editing} onClose={() => setSheetOpen(false)} />
            )}

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                title={`Delete "${deleteTarget?.name}"?`}
                description="This notification channel will be removed permanently."
                confirmLabel="Delete"
                onConfirm={() => {
                    if (!deleteTarget) return;
                    router.delete(`/notification-channels/${deleteTarget.id}`, {
                        preserveScroll: true,
                        onSuccess: () => setDeleteTarget(null),
                    });
                }}
            />
        </>
    );
}

function ChannelMenu({
    testing,
    onTest,
    onEdit,
    onDelete,
}: {
    testing: boolean;
    onTest: () => void;
    onEdit: () => void;
    onDelete: () => void;
}) {
    return (
        <DropdownMenu>
            <DropdownMenuTrigger
                render={
                    <Button
                        variant="ghost"
                        size="icon"
                        aria-label="Channel actions"
                        className="size-7 rounded-lg text-muted-foreground hover:text-foreground focus-visible:ring-0"
                    >
                        <MoreHorizontal className="size-4" />
                    </Button>
                }
            />
            <DropdownMenuContent align="end" className="w-44">
                <DropdownMenuItem disabled={testing} onClick={onTest} className="cursor-pointer gap-2 text-xs">
                    <TestConnectionIcon testing={testing} />
                    {testing ? 'Sending…' : 'Send test'}
                </DropdownMenuItem>
                <DropdownMenuItem onClick={onEdit} className="cursor-pointer gap-2 text-xs">
                    <Pencil className="size-3.5" /> Edit
                </DropdownMenuItem>
                <DropdownMenuItem
                    onClick={onDelete}
                    className="cursor-pointer gap-2 text-xs text-red-700 dark:text-red-400 focus:text-red-600 dark:focus:text-red-400"
                >
                    <Trash2 className="size-3.5" /> Delete
                </DropdownMenuItem>
            </DropdownMenuContent>
        </DropdownMenu>
    );
}
