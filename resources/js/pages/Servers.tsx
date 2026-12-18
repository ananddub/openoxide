import { RowMenu } from '../components/ListKit';
import { Head, Link, router, useForm, useHttp } from '@inertiajs/react';
import { connectionTestFeedback } from '../lib/connectionTest';
import { TestConnectionButton, TestConnectionIcon } from '../components/shared/TestConnectionButton';
import { memoryPercent, useLiveServerMetrics } from '../hooks/useLiveServerMetrics';
import { useRetained } from '../hooks/useRetained';
import { toast } from '../lib/toast';
import { CellTitle, DataTable, PaginationFooter, StatusBadge, Td, Th, Tr, usePagination } from '../components/ui/table';
import {
    Activity,
    Bot,
    CheckCircle2,
    Loader2,
    Network,
    Pencil,
    Plus,
    Server,
    Terminal,
    Trash2,
    Wrench,
    XCircle,
    Zap,
} from 'lucide-react';
import { type FormEvent, useEffect, useMemo, useState } from 'react';
import { LogViewer } from '../components/services/LogViewer';
import { TONE_STYLE } from '../lib/deployment-format';
import { cn } from '../lib/utils';
import { OsLogo } from '../components/OsLogo';
import { dockerLabel, ServerCard } from '../components/servers/ServerCard';
import { SshKeySteps } from '../components/servers/SshKeyInstall';
import { ServerDetailSheet } from '../components/servers/ServerDetailSheet';
import { ServerTerminalModal } from '../components/lazy';
import type { AgentStatus } from '../types/agent';
import { csrfToken } from '../lib/csrfToken';
import { errorMessage } from '../lib/errorMessage';
import {
    ConfirmDialog,
    ListRegion,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    ViewGrid,
    ViewToggle,
    useViewMode,
    FilterMenu,
    ClearFilters,
} from '../components/ListKit';
import { Button } from '../components/ui/button';
import { SearchSelect } from '../components/ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { DropdownMenuItem } from '../components/ui/dropdown';
import { SshKeyIcon, sshKeyOption } from '../components/shared/ResourceIcons';
import { allOption, dotOption, iconOption } from '../components/shared/OptionIcons';

const MAX_RECONNECTS = 10;

const SERVER_TONE = {
    online: 'success',
    offline: 'danger',
    pending: 'warning',
} as const;

function Meter({ percent }: { percent: number | null }) {
    if (percent === null) return <span className="text-muted-foreground">—</span>;

    return (
        <div className="flex w-full items-center gap-2">
            <div className="h-1.5 flex-1 overflow-hidden rounded-full bg-foreground/10">
                <div
                    className={`h-full rounded-full ${percent >= 90 ? 'bg-danger-solid' : percent >= 75 ? 'bg-warning-solid' : 'bg-foreground/60'}`}
                    style={{ width: `${Math.min(100, Math.max(0, percent))}%` }}
                />
            </div>
            <span className="w-9 shrink-0 text-right text-xs text-muted-foreground">{Math.round(percent)}%</span>
        </div>
    );
}

interface SshKey {
    id: number;
    name: string;
    public_key: string;
}

interface Server {
    id: number;
    name: string;
    host: string;
    port: number;
    username: string;
    is_local: boolean | null;
    ssh_key_id?: number | null;
    status: 'pending' | 'online' | 'offline';
    os_info?: string | null;
    docker_version?: string | null;
    agent_version?: string | null;
    agent_status?: AgentStatus;
    transport?: 'auto' | 'agent' | 'ssh';
    swarm_role?: 'manager' | 'worker' | null;
    swarm_state?: string | null;
    cpu_percent: number | null;
    memory_percent: number | null;
    mem_used?: number | null;
    mem_total?: number | null;
    created_at?: string;
    updated_at?: string;
}

export default function Servers({ servers: listed, sshKeys }: { servers: Server[]; sshKeys: SshKey[] }) {
    const { metrics: liveMetrics, feeds: metricFeeds } = useLiveServerMetrics(
        listed.map((server) => server.id),
        true,
    );
    // Pushed figures replace the page's as they arrive, so cards, rows and the sheet move together.
    const servers = useMemo(
        () =>
            listed.map((server) => {
                const live = liveMetrics[server.id];
                return live
                    ? {
                          ...server,
                          cpu_percent: live.cpu_percent,
                          memory_percent: memoryPercent(live),
                          mem_used: live.mem_used,
                          mem_total: live.mem_total,
                      }
                    : server;
            }),
        [listed, liveMetrics],
    );

    const [search, setSearch] = useState('');
    const [statusFilter, setStatusFilter] = useState('all');
    const [transportFilter, setTransportFilter] = useState('all');
    const [view, setView] = useViewMode('servers', 'grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<Server | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<Server | null>(null);
    const [terminalServer, setTerminalServer] = useState<Server | null>(null);
    const [setupServer, setSetupServer] = useState<Server | null>(null);
    const [setupTarget, setSetupTarget] = useState<Server | null>(null);
    const shownSetup = useRetained(setupServer);
    const [setupLogs, setSetupLogs] = useState<string>('');
    const [setupState, setSetupState] = useState<'idle' | 'running' | 'success' | 'failed'>('idle');
    const setupTone =
        TONE_STYLE[
            {
                idle: 'queued',
                running: 'running',
                success: 'success',
                failed: 'failed',
            }[setupState] as 'queued' | 'running' | 'success' | 'failed'
        ];
    const [setupMessage, setSetupMessage] = useState<string | null>(null);
    const [knownIds, setKnownIds] = useState<number[] | null>(null);
    const [onboardId, setOnboardId] = useState<number | null>(null);
    const [sshReady, setSshReady] = useState(false);
    const onboarding = servers.find((s) => s.id === onboardId);
    const onboardKey = sshKeys.find((k) => k.id === onboarding?.ssh_key_id);
    const [settingUpId, setSettingUpId] = useState<number | null>(null);
    const [contextMenu, setContextMenu] = useState<{
        x: number;
        y: number;
        server: Server;
    } | null>(null);
    const shownMenu = useRetained(contextMenu);
    const [testResult, setTestResult] = useState<{
        ok: boolean;
        message: string;
    } | null>(null);
    const testHttp = useHttp();
    // The id outlives `detailOpen` so the sidebar keeps its content while sliding out.
    const [detailId, setDetailId] = useState<number | null>(null);
    const [detailOpen, setDetailOpen] = useState(false);
    const detailServer = servers.find((s) => s.id === detailId);

    const { data, setData, post, patch, processing, reset, errors } = useForm({
        name: '',
        host: '',
        port: 22,
        username: 'root',
        ssh_key_id: sshKeys[0]?.id ?? 0,
        bootstrap_password: '',
    });

    useEffect(() => {
        if (!contextMenu) return;
        const close = () => setContextMenu(null);
        window.addEventListener('click', close);
        window.addEventListener('contextmenu', close);
        return () => {
            window.removeEventListener('click', close);
            window.removeEventListener('contextmenu', close);
        };
    }, [contextMenu]);

    const openCreate = () => {
        setEditing(null);
        setData({
            name: '',
            host: '',
            port: 22,
            username: 'root',
            ssh_key_id: sshKeys[0]?.id ?? 0,
            bootstrap_password: '',
        });
        setTestResult(null);
        setOnboardId(null);
        setSheetOpen(true);
    };

    const openEdit = (server: Server) => {
        setEditing(server);
        setData({
            name: server.name,
            host: server.host,
            port: server.port,
            username: server.username,
            ssh_key_id: server.ssh_key_id ?? sshKeys[0]?.id ?? 0,
            bootstrap_password: '',
        });
        setTestResult(null);
        setOnboardId(null);
        setSheetOpen(true);
    };

    const openDetail = (server: Server) => {
        setDetailId(server.id);
        setDetailOpen(true);
    };

    const leaveDetail = (action: (server: Server) => void) => () => {
        if (!detailServer) return;
        setDetailOpen(false);
        action(detailServer);
    };

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return servers.filter(
            (s) =>
                (statusFilter === 'all' || s.status === statusFilter) &&
                (transportFilter === 'all' || (s.transport ?? 'auto') === transportFilter) &&
                (s.name.toLowerCase().includes(q) || s.host.toLowerCase().includes(q)),
        );
    }, [servers, search, statusFilter, transportFilter]);

    const pagination = usePagination(filtered, 'servers');

    const submit = (e: FormEvent) => {
        e.preventDefault();
        if (editing) {
            patch(`/servers/${editing.id}`, {
                onSuccess: () => {
                    setSheetOpen(false);
                },
            });
            return;
        }
        setKnownIds(servers.map((s) => s.id));
        post('/servers', {
            onError: () => setKnownIds(null),
        });
    };

    // The created server arrives with the refreshed props; continue into SSH onboarding.
    useEffect(() => {
        if (!knownIds) return;
        const created = servers.find((s) => !knownIds.includes(s.id));
        if (!created) return;
        setKnownIds(null);
        setOnboardId(created.id);
        setSshReady(created.status === 'online');
    }, [knownIds, servers]);

    // Poll until the user has pasted the public key on the VPS.
    useEffect(() => {
        if (!sheetOpen || !onboarding || sshReady || !onboarding.ssh_key_id) return;
        let stopped = false;
        const attempt = async () => {
            try {
                const res = await fetch('/servers/test', {
                    method: 'POST',
                    headers: {
                        Accept: 'application/json',
                        'Content-Type': 'application/json',
                        'X-XSRF-TOKEN': csrfToken(),
                    },
                    body: JSON.stringify({
                        host: onboarding.host,
                        port: onboarding.port,
                        username: onboarding.username,
                        ssh_key_id: onboarding.ssh_key_id,
                    }),
                });
                const result = (await res.json()) as { ok?: boolean };
                if (!stopped && result.ok) {
                    setSshReady(true);
                    router.post(`/servers/${onboarding.id}/test`, {}, { preserveScroll: true, preserveState: true });
                }
            } catch {
                // keep polling
            }
        };
        void attempt();
        const timer = window.setInterval(() => void attempt(), 4000);
        return () => {
            stopped = true;
            window.clearInterval(timer);
        };
    }, [sheetOpen, onboarding?.id, sshReady]); // eslint-disable-line react-hooks/exhaustive-deps

    useEffect(() => {
        if (!setupServer) return;

        setSetupLogs('');
        setSetupState('running');
        setSetupMessage(null);
        setSettingUpId(setupServer.id);

        let es: EventSource | null = null;
        let cancelled = false;
        let retry: number | undefined;
        let attempts = 0;

        const fail = (message: string) => {
            setSetupState('failed');
            setSetupMessage(message);
            setSettingUpId(null);
            toast.error(message);
        };

        const follow = () => {
            const source = new EventSource(`/servers/${setupServer.id}/setup/stream`);
            es = source;

            source.onopen = () => {
                // A new stream replays the run from its start.
                setSetupLogs('');
                setSetupMessage(null);
            };

            source.addEventListener('log', (event) => {
                attempts = 0;
                try {
                    const payload = JSON.parse((event as MessageEvent).data) as {
                        text?: string;
                    };
                    if (payload.text) {
                        setSetupLogs((prev) => prev + payload.text);
                    }
                } catch {
                    // ignore malformed line
                }
            });

            source.addEventListener('done', (event) => {
                try {
                    const payload = JSON.parse((event as MessageEvent).data) as {
                        ok?: boolean;
                        message?: string;
                    };
                    setSetupState(payload.ok ? 'success' : 'failed');
                    setSetupMessage(payload.message ?? null);
                    if (payload.ok) {
                        toast.success(payload.message || 'Server setup complete');
                    } else {
                        toast.error(payload.message || 'Server setup failed');
                    }
                } finally {
                    setSettingUpId(null);
                    source.close();
                    router.reload({ only: ['servers'] });
                }
            });

            source.addEventListener('update', (event) => {
                if ((event as MessageEvent).data === '</stream>') {
                    setSettingUpId(null);
                    source.close();
                }
            });

            // Losing the stream says nothing about the queued job, so reconnect instead of failing it.
            source.onerror = () => {
                source.close();
                attempts += 1;
                if (attempts > MAX_RECONNECTS) {
                    setSetupMessage('Connection lost. Setup may still be running; run setup again to reconnect.');
                    setSettingUpId(null);
                    return;
                }
                setSetupMessage('Connection lost. Reconnecting…');
                retry = window.setTimeout(follow, 2000);
            };
        };

        void fetch(`/servers/${setupServer.id}/setup`, {
            method: 'POST',
            headers: { Accept: 'application/json', 'X-XSRF-TOKEN': csrfToken() },
        })
            .then(async (res) => {
                if (cancelled) return;
                if (!res.ok) {
                    fail(errorMessage(await res.text()) ?? 'Server setup could not be started.');
                    return;
                }
                follow();
            })
            .catch(() => {
                if (!cancelled) fail('Server setup could not be started.');
            });

        return () => {
            cancelled = true;
            window.clearTimeout(retry);
            setSettingUpId(null);
            es?.close();
        };
    }, [setupServer]);

    const runSetup = (server: Server) => {
        setSetupServer(server);
    };

    const testFormConnection = () => {
        setTestResult(null);
        testHttp.setData({
            host: data.host,
            port: data.port,
            username: data.username,
            ssh_key_id: data.ssh_key_id,
        });
        void testHttp.post(
            '/servers/test',
            connectionTestFeedback({
                successMessage: 'SSH connection succeeded.',
                failureMessage: 'SSH connection failed.',
                strictSuccess: true,
                onResult: setTestResult,
            }),
        );
    };

    const testConnection = (id: number) => {
        router.post(`/servers/${id}/test`);
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        router.delete(`/servers/${deleteTarget.id}`, {
            onFinish: () => setDeleteTarget(null),
        });
    };

    return (
        <>
            {metricFeeds}
            <Head title="Remote Servers" />
            <SectionHeader
                title="Remote Servers"
                description="Bare-metal and VPS hosts OpenOxide provisions and deploys your services onto over SSH."
                action={
                    <button
                        type="button"
                        onClick={() => openCreate()}
                        className="flex h-9 items-center gap-1.5 rounded-md bg-primary px-3 text-xs font-medium text-primary-foreground transition-opacity hover:opacity-90"
                    >
                        <Plus className="size-3.5" />
                        New Server
                    </button>
                }
            />

            <Toolbar action={<ViewToggle view={view} onChange={setView} />}>
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search servers by name or host..." />
                <FilterMenu
                    title="Status"
                    value={statusFilter}
                    onChange={setStatusFilter}
                    options={[
                        allOption('all', 'All statuses', Activity),
                        dotOption('online', 'Online', 'success'),
                        dotOption('offline', 'Offline', 'danger'),
                        dotOption('pending', 'Pending', 'warning', true),
                    ]}
                />
                <FilterMenu
                    title="Transport"
                    value={transportFilter}
                    onChange={setTransportFilter}
                    options={[
                        allOption('all', 'All transports', Network),
                        iconOption('auto', 'Auto', Zap),
                        iconOption('agent', 'Agent', Bot),
                        iconOption('ssh', 'SSH', Terminal),
                    ]}
                />
                {(search || statusFilter !== 'all' || transportFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setStatusFilter('all');
                            setTransportFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-border p-12 text-center text-sm text-muted-foreground">
                        {servers.length === 0
                            ? 'No servers yet. Click "New Server" to connect your first host over SSH.'
                            : 'No servers match your filters.'}
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((server) => (
                            <ServerCard
                                key={server.id}
                                server={server}
                                settingUp={settingUpId === server.id}
                                onOpen={() => openDetail(server)}
                                onContextMenu={(e) => {
                                    e.preventDefault();
                                    e.stopPropagation();
                                    setContextMenu({
                                        x: Math.min(e.clientX, window.innerWidth - 190),
                                        y: Math.min(e.clientY, window.innerHeight - 180),
                                        server,
                                    });
                                }}
                            />
                        ))}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="servers"
                        head={
                            <>
                                <Th first>Server</Th>
                                <Th width={130}>Status</Th>
                                <Th className="max-lg:hidden">System</Th>
                                <Th width={130} className="max-xl:hidden">
                                    CPU
                                </Th>
                                <Th width={130} className="max-xl:hidden">
                                    Memory
                                </Th>
                                <Th align="right" width={64}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="server" />}
                    >
                        {pagination.paged.map((server) => (
                            <Tr
                                key={server.id}
                                onClick={() => openDetail(server)}
                                onContextMenu={(e) => {
                                    e.preventDefault();
                                    e.stopPropagation();
                                    setContextMenu({
                                        x: Math.min(e.clientX, window.innerWidth - 190),
                                        y: Math.min(e.clientY, window.innerHeight - 220),
                                        server,
                                    });
                                }}
                            >
                                <Td first>
                                    <CellTitle
                                        icon={<OsLogo osInfo={server.os_info} />}
                                        title={server.name}
                                        subtitle={`${server.username}@${server.host}:${server.port}`}
                                        mono
                                    />
                                </Td>
                                <Td>
                                    <div className="flex flex-col items-start gap-0.5">
                                        <StatusBadge tone={SERVER_TONE[server.status]}>
                                            <span className="capitalize">{server.status}</span>
                                        </StatusBadge>
                                        {server.agent_version && (
                                            <span className="text-[11px]/4 text-muted-foreground">
                                                Agent {server.agent_status ?? 'disconnected'}
                                            </span>
                                        )}
                                    </div>
                                </Td>
                                <Td className="max-lg:hidden">
                                    {server.os_info || server.docker_version ? (
                                        <div
                                            className="min-w-0"
                                            title={[server.os_info, server.docker_version].filter(Boolean).join(' · ')}
                                        >
                                            <div className="truncate">
                                                {server.os_info?.replace(/\s*\([^)]*\)/, '') ?? 'Unknown OS'}
                                            </div>
                                            <div className="truncate text-xs/4 text-muted-foreground">
                                                {dockerLabel(server.docker_version)}
                                            </div>
                                        </div>
                                    ) : (
                                        <span className="text-muted-foreground">Not detected</span>
                                    )}
                                </Td>
                                <Td className="max-xl:hidden">
                                    <Meter percent={server.cpu_percent} />
                                </Td>
                                <Td className="max-xl:hidden">
                                    <Meter percent={server.memory_percent} />
                                </Td>
                                <Td align="right">
                                    <RowMenu
                                        label={server.name}
                                        onEdit={server.is_local ? undefined : () => openEdit(server)}
                                        onDelete={server.is_local ? undefined : () => setDeleteTarget(server)}
                                    >
                                        <DropdownMenuItem
                                            onClick={() => testConnection(server.id)}
                                            className="gap-2 text-xs"
                                        >
                                            <TestConnectionIcon testing={false} /> Test connection
                                        </DropdownMenuItem>
                                        <DropdownMenuItem
                                            onClick={() => setTerminalServer(server)}
                                            className="gap-2 text-xs"
                                        >
                                            <Terminal className="size-3.5" /> Terminal
                                        </DropdownMenuItem>
                                    </RowMenu>
                                </Td>
                            </Tr>
                        ))}
                    </DataTable>
                )}
            </ListRegion>

            <Sheet
                open={sheetOpen}
                onOpenChange={setSheetOpen}
                onOpenChangeComplete={(open) => {
                    if (!open) {
                        reset('name', 'host', 'bootstrap_password');
                        setEditing(null);
                        setTestResult(null);
                        setOnboardId(null);
                    }
                }}
            >
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>
                            {editing
                                ? `Edit ${editing.name}`
                                : onboarding
                                  ? `Connect ${onboarding.name}`
                                  : 'New Server'}
                        </SheetTitle>
                        <SheetDescription>Connect any VPS or bare-metal node directly over SSH.</SheetDescription>
                    </SheetHeader>

                    {onboarding ? (
                        <>
                            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                                <div className="text-xs text-muted-foreground">
                                    <span className="font-mono text-foreground">
                                        {onboarding.username}@{onboarding.host}:{onboarding.port}
                                    </span>{' '}
                                    was added.
                                </div>
                                {sshReady ? (
                                    <div className="flex items-start gap-2 rounded-lg border border-success-border bg-success-bg px-3 py-2.5 text-xs text-success">
                                        <CheckCircle2 className="mt-0.5 size-3.5 shrink-0" />
                                        <span>SSH connected. Run Setup Server to install Docker, Swarm and tools?</span>
                                    </div>
                                ) : (
                                    <>
                                        {onboardKey ? (
                                            <SshKeySteps
                                                username={onboarding.username}
                                                host={onboarding.host}
                                                port={onboarding.port}
                                                keyName={onboardKey.name}
                                                publicKey={onboardKey.public_key}
                                            />
                                        ) : (
                                            <p className="text-xs text-danger">SSH key not found.</p>
                                        )}
                                        <div className="flex items-center gap-2 rounded-lg border border-border bg-secondary/40 px-3 py-2.5 text-xs text-muted-foreground">
                                            <Loader2 className="size-3.5 shrink-0 animate-spin" />
                                            Waiting for SSH to connect… this updates automatically.
                                        </div>
                                    </>
                                )}
                            </div>
                            <SheetFooter className="justify-between">
                                <Button type="button" variant="ghost" onClick={() => setSheetOpen(false)}>
                                    {sshReady ? 'Skip for now' : 'Close'}
                                </Button>
                                {sshReady && (
                                    <Button
                                        type="button"
                                        className="h-10 px-5"
                                        onClick={() => {
                                            setSheetOpen(false);
                                            runSetup(onboarding);
                                        }}
                                    >
                                        <Wrench className="size-3.5" /> Setup Server
                                    </Button>
                                )}
                            </SheetFooter>
                        </>
                    ) : sshKeys.length === 0 && !editing?.is_local ? (
                        <div className="p-6">
                            <div className="rounded-lg border border-border bg-secondary/40 p-4 text-xs text-muted-foreground">
                                Create an{' '}
                                <Link href="/ssh-keys" className="font-medium text-foreground underline">
                                    SSH Key
                                </Link>{' '}
                                first before adding a server.
                            </div>
                        </div>
                    ) : (
                        <>
                            <form
                                id="server-create-form"
                                onSubmit={submit}
                                className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6"
                            >
                                <div>
                                    <label className="mb-1.5 block text-xs font-medium text-foreground">Name</label>
                                    <input
                                        type="text"
                                        value={data.name}
                                        onChange={(e) => setData('name', e.target.value)}
                                        placeholder="prod-01"
                                        className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground focus:border-ring focus:outline-none"
                                        required
                                        autoFocus
                                    />
                                    {errors.name && <p className="mt-1 text-xs text-danger">{errors.name}</p>}
                                </div>

                                {!editing?.is_local && (
                                    <div>
                                        <label className="mb-1.5 block text-xs font-medium text-foreground">
                                            Host / IP
                                        </label>
                                        <input
                                            type="text"
                                            value={data.host}
                                            onChange={(e) => setData('host', e.target.value)}
                                            placeholder="203.0.113.10"
                                            className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                            required
                                        />
                                        {errors.host && <p className="mt-1 text-xs text-danger">{errors.host}</p>}
                                    </div>
                                )}

                                <div className="grid grid-cols-2 gap-3">
                                    <div>
                                        <label className="mb-1.5 block text-xs font-medium text-foreground">User</label>
                                        <input
                                            type="text"
                                            value={data.username}
                                            onChange={(e) => setData('username', e.target.value)}
                                            className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                            required
                                        />
                                    </div>
                                    <div>
                                        <label className="mb-1.5 block text-xs font-medium text-foreground">Port</label>
                                        <input
                                            type="number"
                                            value={data.port}
                                            onChange={(e) => setData('port', Number(e.target.value))}
                                            className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none"
                                            required
                                        />
                                    </div>
                                    <p className="col-span-2 -mt-1 text-[11px] text-muted-foreground">
                                        Use &quot;root&quot; or a non-root user with passwordless sudo access.
                                    </p>
                                </div>

                                <div>
                                    <label className="mb-1.5 block text-xs font-medium text-foreground">SSH Key</label>
                                    <SearchSelect
                                        searchable
                                        aria-label="SSH Key"
                                        searchPlaceholder="Search SSH keys…"
                                        placeholder="Select an SSH key"
                                        value={String(data.ssh_key_id)}
                                        onValueChange={(v) => setData('ssh_key_id', Number(v))}
                                        options={[
                                            ...(editing?.is_local &&
                                            editing.ssh_key_id &&
                                            !sshKeys.some((k) => k.id === editing.ssh_key_id)
                                                ? [
                                                      {
                                                          value: String(editing.ssh_key_id),
                                                          label: 'Panel-managed key',
                                                          icon: <SshKeyIcon size="sm" />,
                                                      },
                                                  ]
                                                : []),
                                            ...sshKeys.map(sshKeyOption),
                                        ]}
                                    />
                                    {errors.ssh_key_id && (
                                        <p className="mt-1 text-xs text-danger">{errors.ssh_key_id}</p>
                                    )}
                                </div>

                                {!editing && (
                                    <div>
                                        <label className="mb-1.5 block text-xs font-medium text-foreground">
                                            Bootstrap Password (Optional — 1-time SSH key install)
                                        </label>
                                        <input
                                            type="password"
                                            value={data.bootstrap_password}
                                            onChange={(e) => setData('bootstrap_password', e.target.value)}
                                            placeholder="Never stored; installs your public key once"
                                            className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground focus:border-ring focus:outline-none"
                                        />
                                    </div>
                                )}

                                {testResult && (
                                    <div
                                        className={`flex items-start gap-2 rounded-lg border px-3 py-2.5 text-xs ${
                                            testResult.ok
                                                ? 'border-success-border bg-success-bg text-success'
                                                : 'border-danger-border bg-danger-bg text-danger'
                                        }`}
                                    >
                                        {testResult.ok ? (
                                            <CheckCircle2 className="mt-0.5 size-3.5 shrink-0" />
                                        ) : (
                                            <XCircle className="mt-0.5 size-3.5 shrink-0" />
                                        )}
                                        <span className="break-words">{testResult.message}</span>
                                    </div>
                                )}
                            </form>

                            <SheetFooter className="justify-between">
                                {!editing?.is_local && (
                                    <TestConnectionButton
                                        testing={testHttp.processing}
                                        onClick={testFormConnection}
                                        disabled={!data.host.trim() || !data.ssh_key_id}
                                    />
                                )}
                                <Button
                                    type="submit"
                                    form="server-create-form"
                                    disabled={processing}
                                    className="ml-auto h-10 px-5"
                                >
                                    {processing
                                        ? editing
                                            ? 'Saving...'
                                            : 'Creating...'
                                        : editing
                                          ? 'Save Changes'
                                          : 'Create'}
                                </Button>
                            </SheetFooter>
                        </>
                    )}
                </SheetContent>
            </Sheet>

            {shownMenu && (
                <div
                    data-closed={contextMenu ? undefined : ''}
                    style={{ top: `${shownMenu.y}px`, left: `${shownMenu.x}px` }}
                    className="popup-pop fixed z-50 w-44 rounded-lg border bg-popover/95 p-1 text-foreground shadow-md backdrop-blur-md"
                    onClick={(e) => e.stopPropagation()}
                >
                    <button
                        type="button"
                        onClick={() => {
                            const srv = shownMenu.server;
                            setContextMenu(null);
                            testConnection(srv.id);
                        }}
                        className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium hover:bg-muted"
                    >
                        <TestConnectionIcon testing={false} />
                        Test connection
                    </button>
                    {!shownMenu.server.is_local && (
                        <button
                            type="button"
                            onClick={() => {
                                const srv = shownMenu.server;
                                setContextMenu(null);
                                openEdit(srv);
                            }}
                            className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium hover:bg-muted"
                        >
                            <Pencil className="size-3.5" />
                            Edit
                        </button>
                    )}
                    <button
                        type="button"
                        onClick={() => {
                            const srv = shownMenu.server;
                            setContextMenu(null);
                            setTerminalServer(srv);
                        }}
                        className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium hover:bg-muted"
                    >
                        <Terminal className="size-3.5" />
                        Terminal
                    </button>
                    {!shownMenu.server.is_local && (
                        <>
                            <div className="my-1 h-px bg-border" />
                            <button
                                type="button"
                                onClick={() => {
                                    const srv = shownMenu.server;
                                    setContextMenu(null);
                                    setDeleteTarget(srv);
                                }}
                                className="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left text-xs font-medium text-danger hover:bg-danger-bg"
                            >
                                <Trash2 className="size-3.5" />
                                Delete
                            </button>
                        </>
                    )}
                </div>
            )}

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                onConfirm={confirmDelete}
                title="Delete Server"
                description={`Are you sure you want to delete "${deleteTarget?.name}" (${deleteTarget?.host})?`}
            />

            {/* Setup Live Logs Sidebar Sheet */}
            <Sheet
                open={!!setupServer}
                onOpenChange={(open) => {
                    if (!open) setSetupServer(null);
                }}
            >
                <SheetContent side="right" className="overflow-hidden p-0 sm:data-[side=right]:max-w-[920px]">
                    {shownSetup && (
                        <>
                            <SheetHeader className="gap-2.5 pr-14">
                                <div className="flex flex-wrap items-center gap-2.5">
                                    <SheetTitle>Setup — {shownSetup.name}</SheetTitle>
                                    {setupState !== 'idle' && (
                                        <span className="inline-flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground">
                                            <span
                                                className={cn(
                                                    'size-1.5 rounded-full',
                                                    setupTone.dot,
                                                    setupTone.pulse && 'animate-pulse',
                                                )}
                                            />
                                            {setupTone.label}
                                        </span>
                                    )}
                                </div>
                                <SheetDescription className="font-mono">
                                    {shownSetup.username}@{shownSetup.host}:{shownSetup.port}
                                </SheetDescription>
                            </SheetHeader>

                            {setupMessage && (
                                <div
                                    className={cn(
                                        'mx-5 my-3 rounded-lg border px-3 py-2 text-xs',
                                        setupState === 'success'
                                            ? 'border-success-border bg-success-bg text-success'
                                            : 'border-danger-border bg-danger-bg text-danger',
                                    )}
                                >
                                    {setupMessage}
                                </div>
                            )}

                            <LogViewer
                                logs={setupLogs}
                                live={setupState === 'running'}
                                className="flex-1"
                                lineClassName={(line) =>
                                    line.trimStart().startsWith('==>') ? 'font-medium text-foreground' : ''
                                }
                                emptyText={
                                    setupState === 'running' ? 'Waiting for SSH output...' : 'No SSH setup output.'
                                }
                            />
                        </>
                    )}
                </SheetContent>
            </Sheet>

            <ServerDetailSheet
                server={detailServer}
                open={detailOpen}
                onClose={() => setDetailOpen(false)}
                onDelete={leaveDetail(setDeleteTarget)}
                onSetup={leaveDetail(setSetupTarget)}
            />

            <ConfirmDialog
                open={!!setupTarget}
                onClose={() => setSetupTarget(null)}
                onConfirm={() => {
                    if (setupTarget) runSetup(setupTarget);
                    setSetupTarget(null);
                }}
                title="Setup Server?"
                description={`This installs Docker, Swarm and the tools OpenOxide needs on "${setupTarget?.name}" over SSH.`}
                confirmLabel="Setup Server"
                tone="default"
            />

            <ServerTerminalModal server={terminalServer} onClose={() => setTerminalServer(null)} />
        </>
    );
}
