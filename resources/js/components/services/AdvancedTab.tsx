import { ServerOptionIcon } from '../OsLogo';
import { router } from '@inertiajs/react';
import {
    Activity,
    AlertTriangle,
    ArrowRightLeft,
    Ban,
    Cable,
    Check,
    CircleOff,
    Cpu,
    FileText,
    Folder,
    HardDrive,
    HeartPulse,
    Layers,
    Lock,
    Network,
    Pencil,
    Plus,
    Radio,
    RotateCw,
    Server,
    Settings2,
    Terminal,
    Trash2,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { SectionHeader } from '../ListKit';
import { FormErrors } from '../shared/FormErrors';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect, type SearchSelectOption } from '../ui/search-select';
import { SettingsSheet, SheetField, SheetGroup } from './SettingsSheet';
import {
    baseUpdatePayload,
    type EnvironmentItem,
    INPUT_CLS,
    type ServerItem,
    type ServiceDetail,
    type ServiceMountItem,
    type ServicePortItem,
    type ServiceRedirectItem,
    type ServiceSecurityItem,
    TEXTAREA_CLS,
} from './types';

const PRESETS = [
    {
        id: 'micro',
        label: 'Micro',
        cpu: '0.25',
        mem: '256m',
        desc: 'Light workloads and background jobs.',
    },
    {
        id: 'small',
        label: 'Small',
        cpu: '0.5',
        mem: '512m',
        desc: 'Most applications. Recommended.',
    },
    {
        id: 'medium',
        label: 'Medium',
        cpu: '1',
        mem: '1024m',
        desc: 'Busy APIs and moderate traffic.',
    },
    {
        id: 'large',
        label: 'Large',
        cpu: '2',
        mem: '2048m',
        desc: 'Heavy compute and high traffic.',
    },
];

const RESTART_POLICIES: SearchSelectOption[] = [
    {
        value: 'unless-stopped',
        label: 'Unless stopped (default)',
        icon: <RotateCw className="size-4 text-muted-foreground" />,
    },
    {
        value: 'always',
        label: 'Always',
        icon: <RotateCw className="size-4 text-emerald-600" />,
    },
    {
        value: 'on-failure',
        label: 'On failure',
        icon: <AlertTriangle className="size-4 text-amber-500" />,
    },
    {
        value: 'no',
        label: 'Never',
        icon: <CircleOff className="size-4 text-muted-foreground" />,
    },
];

const LOG_DRIVERS: SearchSelectOption[] = [
    {
        value: 'default',
        label: 'Server default',
        icon: <Server className="size-4 text-muted-foreground" />,
    },
    {
        value: 'json-file',
        label: 'json-file',
        icon: <FileText className="size-4 text-muted-foreground" />,
    },
    {
        value: 'local',
        label: 'local',
        icon: <HardDrive className="size-4 text-muted-foreground" />,
    },
    {
        value: 'journald',
        label: 'journald',
        icon: <Terminal className="size-4 text-muted-foreground" />,
    },
    {
        value: 'syslog',
        label: 'syslog',
        icon: <Radio className="size-4 text-muted-foreground" />,
    },
    {
        value: 'none',
        label: 'none',
        icon: <Ban className="size-4 text-muted-foreground" />,
    },
];

function OptionSelect({
    value,
    onChange,
    options,
}: {
    value: string;
    onChange: (value: string) => void;
    options: SearchSelectOption[];
}) {
    return <SearchSelect value={value} onValueChange={onChange} options={options} />;
}

export function AdvancedTab({
    service,
    environments,
    servers,
    ports,
    mounts,
    redirects,
    securities,
}: {
    service: ServiceDetail;
    environments: EnvironmentItem[];
    servers: ServerItem[];
    ports: ServicePortItem[];
    mounts: ServiceMountItem[];
    redirects: ServiceRedirectItem[];
    securities: ServiceSecurityItem[];
}) {
    const [errors, setErrors] = useState<Record<string, string>>({});
    const [pullImages, setPullImages] = useState(service.pull_images);

    // Runtime
    const [restartPolicy, setRestartPolicy] = useState(service.restart_policy || 'unless-stopped');
    const [stopGrace, setStopGrace] = useState(String(service.stop_grace_period ?? ''));
    const [logDriver, setLogDriver] = useState(service.log_driver || 'default');
    const [labels, setLabels] = useState(service.container_labels || '');
    const [healthCommand, setHealthCommand] = useState(service.healthcheck_command || '');
    const [healthInterval, setHealthInterval] = useState(String(service.healthcheck_interval || 30));
    const [healthTimeout, setHealthTimeout] = useState(String(service.healthcheck_timeout || 10));
    const [healthRetries, setHealthRetries] = useState(String(service.healthcheck_retries || 3));

    // Basic auth
    const [username, setUsername] = useState('');
    const [password, setPassword] = useState('');
    const [editingUser, setEditingUser] = useState<ServiceSecurityItem | null>(null);

    // General
    const [startCommand, setStartCommand] = useState(service.start_command || '');
    const [commandArgs, setCommandArgs] = useState(service.command_args || '');
    const [watchPaths, setWatchPaths] = useState(service.watch_paths || '');
    const [submodules, setSubmodules] = useState(service.enable_submodules);
    const [autoDeploy, setAutoDeploy] = useState(service.auto_deploy);
    const [serverId, setServerId] = useState(String(service.server_id ?? 'none'));
    const [envId, setEnvId] = useState(String(service.environment_id ?? 'none'));
    const [savingGeneral, setSavingGeneral] = useState(false);

    // Ports
    const [pubPort, setPubPort] = useState('');
    const [targetPort, setTargetPort] = useState(String(service.port || 3000));
    const [protocol, setProtocol] = useState('TCP');
    const [savingPort, setSavingPort] = useState(false);
    const [editingPort, setEditingPort] = useState<ServicePortItem | null>(null);

    // Mounts
    const [mountType, setMountType] = useState('volume');
    const [mountSource, setMountSource] = useState('');
    const [mountTarget, setMountTarget] = useState('');
    const [mountContent, setMountContent] = useState('');
    const [mountReadOnly, setMountReadOnly] = useState(false);
    const [savingMount, setSavingMount] = useState(false);
    const [editingMount, setEditingMount] = useState<ServiceMountItem | null>(null);

    // Redirects
    const [regex, setRegex] = useState('');
    const [replacement, setReplacement] = useState('');
    const [permanent, setPermanent] = useState(true);
    const [savingRedirect, setSavingRedirect] = useState(false);
    const [editingRedirect, setEditingRedirect] = useState<ServiceRedirectItem | null>(null);

    // Resources
    const [cpuLimit, setCpuLimit] = useState(service.cpu_limit || '');
    const [memLimit, setMemLimit] = useState(service.memory_limit || '');
    const [memRes, setMemRes] = useState(service.memory_reservation || '');
    const [savingResources, setSavingResources] = useState(false);

    // Networking
    const [customNetworks, setCustomNetworks] = useState(service.custom_networks || '');
    const [savingNetworks, setSavingNetworks] = useState(false);
    const [savingRuntime, setSavingRuntime] = useState(false);

    // Danger
    const [removeData, setRemoveData] = useState(false);
    const [confirmDelete, setConfirmDelete] = useState(false);

    useEffect(() => {
        setStartCommand(service.start_command || '');
        setCommandArgs(service.command_args || '');
        setWatchPaths(service.watch_paths || '');
        setSubmodules(service.enable_submodules);
        setAutoDeploy(service.auto_deploy);
        setServerId(String(service.server_id ?? 'none'));
        setEnvId(String(service.environment_id ?? 'none'));
        setCpuLimit(service.cpu_limit || '');
        setMemLimit(service.memory_limit || '');
        setMemRes(service.memory_reservation || '');
        setCustomNetworks(service.custom_networks || '');
        setPullImages(service.pull_images);
        setRestartPolicy(service.restart_policy || 'unless-stopped');
        setStopGrace(String(service.stop_grace_period ?? ''));
        setLogDriver(service.log_driver || 'default');
        setLabels(service.container_labels || '');
        setHealthCommand(service.healthcheck_command || '');
        setHealthInterval(String(service.healthcheck_interval || 30));
        setHealthTimeout(String(service.healthcheck_timeout || 10));
        setHealthRetries(String(service.healthcheck_retries || 3));
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [service.id]);

    const isApp = service.kind === 'app';
    const isCompose = service.kind === 'compose';
    const isStack = service.compose_type?.toUpperCase() === 'STACK';

    const visit = (busy: (value: boolean) => void, done?: () => void) => {
        busy(true);
        setErrors({});
        return {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => done?.(),
            onError: (failed: Record<string, string>) => setErrors(failed),
            onFinish: () => busy(false),
        };
    };

    const save = (fields: Record<string, unknown>, busy: (value: boolean) => void) =>
        router.patch(
            `/services/${service.id}`,
            { ...baseUpdatePayload(service), ...(fields as Record<string, string>) },
            visit(busy),
        );

    const saveGeneral = () =>
        save(
            {
                start_command: startCommand || null,
                command_args: commandArgs || null,
                watch_paths: watchPaths || null,
                enable_submodules: submodules,
                auto_deploy: autoDeploy,
                pull_images: pullImages,
                server_id: serverId === 'none' ? null : Number(serverId),
                environment_id: envId === 'none' ? null : Number(envId),
            },
            setSavingGeneral,
        );

    const addPort = () => {
        if (!pubPort.trim() || !targetPort.trim()) return;
        const payload = {
            published_port: Number(pubPort),
            target_port: Number(targetPort),
            protocol,
        };
        const options = visit(setSavingPort, () => {
            setPubPort('');
            setEditingPort(null);
        });
        if (editingPort) {
            router.patch(
                `/service-ports/${editingPort.id}`,
                { ...payload, publish_mode: editingPort.publish_mode },
                options,
            );
        } else {
            router.post(`/services/${service.id}/ports`, payload, options);
        }
    };

    const editPort = (p: ServicePortItem) => {
        setEditingPort(p);
        setPubPort(String(p.published_port));
        setTargetPort(String(p.target_port));
        setProtocol(p.protocol);
    };

    const cancelPortEdit = () => {
        setEditingPort(null);
        setPubPort('');
        setTargetPort(String(service.port || 3000));
        setProtocol('TCP');
    };

    const addMount = () => {
        const type = isCompose ? 'file' : mountType;
        const source = mountSource.trim();
        const target = isCompose ? `/opt/openoxide/compose/${service.id}/files/${source}` : mountTarget.trim();
        if (!source || !target) {
            toast.error(isCompose ? 'File name is required' : 'Mount source and target are required');
            return;
        }
        const payload = {
            mount_type: type,
            source,
            target,
            content: type === 'file' ? mountContent : null,
            read_only: mountReadOnly,
        };
        const options = visit(setSavingMount, () => {
            setMountSource('');
            setMountTarget('');
            setMountContent('');
            setMountReadOnly(false);
            setEditingMount(null);
        });
        if (editingMount) router.patch(`/service-mounts/${editingMount.id}`, payload, options);
        else router.post(`/services/${service.id}/mounts`, payload, options);
    };

    const editMount = (m: ServiceMountItem) => {
        setEditingMount(m);
        setMountType(m.mount_type);
        setMountSource(m.source);
        setMountTarget(m.target);
        setMountContent(m.content ?? '');
        setMountReadOnly(m.read_only);
    };

    const cancelMountEdit = () => {
        setEditingMount(null);
        setMountSource('');
        setMountTarget('');
        setMountContent('');
        setMountReadOnly(false);
    };

    const addRedirect = () => {
        if (!regex.trim() || !replacement.trim()) {
            toast.error('Regex and replacement are required');
            return;
        }
        const payload = {
            regex: regex.trim(),
            replacement: replacement.trim(),
            permanent,
        };
        const options = visit(setSavingRedirect, () => {
            setRegex('');
            setReplacement('');
            setEditingRedirect(null);
        });
        if (editingRedirect) router.patch(`/service-redirects/${editingRedirect.id}`, payload, options);
        else router.post(`/services/${service.id}/redirects`, payload, options);
    };

    const editRedirect = (r: ServiceRedirectItem) => {
        setEditingRedirect(r);
        setRegex(r.regex);
        setReplacement(r.replacement);
        setPermanent(r.permanent);
    };

    const cancelRedirectEdit = () => {
        setEditingRedirect(null);
        setRegex('');
        setReplacement('');
        setPermanent(true);
    };

    const addUser = () => {
        if (!username.trim() || (!password && !editingUser)) {
            toast.error('Username and password are required');
            return;
        }
        const payload = { username: username.trim(), password };
        const options = visit(setSavingRuntime, () => {
            setUsername('');
            setPassword('');
            setEditingUser(null);
        });
        if (editingUser) router.patch(`/service-security/${editingUser.id}`, payload, options);
        else router.post(`/services/${service.id}/security`, payload, options);
    };

    const editUser = (user: ServiceSecurityItem) => {
        setEditingUser(user);
        setUsername(user.username);
        setPassword('');
    };

    const cancelUserEdit = () => {
        setEditingUser(null);
        setUsername('');
        setPassword('');
    };

    const saveResources = () =>
        save(
            {
                cpu_limit: cpuLimit || null,
                memory_limit: memLimit || null,
                memory_reservation: memRes || null,
            },
            setSavingResources,
        );

    const saveRuntime = () =>
        save(
            {
                restart_policy: restartPolicy,
                stop_grace_period: stopGrace.trim() === '' ? null : Number(stopGrace),
                log_driver: logDriver === 'default' ? null : logDriver,
                container_labels: labels || null,
                healthcheck_command: healthCommand || null,
                healthcheck_interval: Number(healthInterval) || 30,
                healthcheck_timeout: Number(healthTimeout) || 10,
                healthcheck_retries: Number(healthRetries) || 3,
            },
            setSavingRuntime,
        );

    const saveNetworks = () => save({ custom_networks: customNetworks || null }, setSavingNetworks);

    const kindDesc =
        service.kind === 'compose' ? 'compose stack' : service.kind === 'database' ? 'database' : 'application';

    return (
        <div className="flex w-full flex-col gap-6 pb-6">
            <SectionHeader
                title="Advanced"
                description={`Low-level settings for this ${kindDesc}. Container settings apply on the next deploy.`}
            />

            <div className="overflow-hidden rounded-xl border border-border bg-card">
                {/* 1. General */}
                <SettingsSheet
                    title={isApp || isCompose ? 'General' : 'Command & Arguments'}
                    description={
                        isApp
                            ? 'Container command, arguments and git watch behaviour'
                            : isCompose
                              ? 'Command, auto-deploy, target server and environment'
                              : 'Startup overrides for the database container'
                    }
                    icon={<Settings2 className="size-4" />}
                    footer={
                        <Button
                            type="button"
                            onClick={saveGeneral}
                            disabled={savingGeneral}
                            className="h-9 gap-1.5 px-4 text-sm"
                        >
                            {savingGeneral ? 'Saving...' : 'Save changes'}
                        </Button>
                    }
                >
                    <SheetGroup
                        title={isCompose ? 'Deployment command' : 'Container command'}
                        description={
                            isCompose
                                ? isStack
                                    ? 'Deployed to Swarm with docker stack deploy.'
                                    : 'Deployed with docker compose up.'
                                : isApp
                                  ? 'Override how the container starts and what it watches.'
                                  : 'Override how the container starts.'
                        }
                    >
                        <div className="flex flex-col gap-4">
                            <SheetField
                                label={
                                    isCompose ? (isStack ? 'Extra deploy flags' : 'Custom command') : 'Start command'
                                }
                                hint={
                                    isCompose
                                        ? isStack
                                            ? 'Added to docker stack deploy. The compose file, --prune and --with-registry-auth are always set.'
                                            : 'Replaces up -d --remove-orphans. Written after docker compose; project, file and env file are set for you.'
                                        : "Leave blank for the image's default. Not run by a shell."
                                }
                            >
                                <input
                                    placeholder={
                                        isCompose
                                            ? isStack
                                                ? '--resolve-image always'
                                                : 'up -d --force-recreate'
                                            : 'node server.js'
                                    }
                                    value={startCommand}
                                    onChange={(e) => setStartCommand(e.target.value)}
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                            {!isCompose && (
                                <SheetField label="Command arguments">
                                    <input
                                        placeholder="--port 3000"
                                        value={commandArgs}
                                        onChange={(e) => setCommandArgs(e.target.value)}
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                </SheetField>
                            )}
                            {isCompose && !isStack && (
                                <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                                    <Checkbox checked={pullImages} onCheckedChange={(c) => setPullImages(Boolean(c))} />
                                    Pull latest images on deploy (ignored with a custom command)
                                </label>
                            )}
                            {isApp && (
                                <>
                                    <SheetField
                                        label="Watch paths"
                                        hint="Comma-separated paths that trigger a rebuild on push."
                                    >
                                        <input
                                            placeholder="src, package.json"
                                            value={watchPaths}
                                            onChange={(e) => setWatchPaths(e.target.value)}
                                            className={cn(INPUT_CLS, 'font-mono')}
                                        />
                                    </SheetField>
                                    <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                                        <Checkbox
                                            checked={submodules}
                                            onCheckedChange={(c) => setSubmodules(Boolean(c))}
                                        />
                                        Enable git submodules during build
                                    </label>
                                </>
                            )}
                            {(isApp || isCompose) && (
                                <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                                    <Checkbox checked={autoDeploy} onCheckedChange={(c) => setAutoDeploy(Boolean(c))} />
                                    Auto-deploy on push
                                </label>
                            )}
                        </div>
                    </SheetGroup>
                    {(isApp || isCompose) && (
                        <SheetGroup
                            title="Target placement"
                            description={
                                isCompose
                                    ? 'Server and environment for this stack. Changing the server does not stop containers on the old one.'
                                    : 'Server and environment this service belongs to.'
                            }
                        >
                            <div className="grid gap-4 sm:grid-cols-2">
                                <SheetField label="Target server">
                                    <SearchSelect
                                        searchable
                                        aria-label="Target server"
                                        searchPlaceholder="Search servers…"
                                        value={serverId}
                                        onValueChange={setServerId}
                                        options={[
                                            {
                                                value: 'none',
                                                label: 'No server',
                                                icon: <Server className="size-4 shrink-0 text-muted-foreground" />,
                                            },
                                            ...servers.map((s) => ({
                                                value: String(s.id),
                                                label: s.name,
                                                detail: s.host,
                                                icon: <ServerOptionIcon server={s} />,
                                            })),
                                        ]}
                                    />
                                </SheetField>
                                <SheetField label="Environment">
                                    <SearchSelect
                                        searchable
                                        aria-label="Environment"
                                        searchPlaceholder="Search environments…"
                                        value={envId}
                                        onValueChange={setEnvId}
                                        options={[
                                            {
                                                value: 'none',
                                                label: 'Default',
                                                icon: <Layers className="size-4 text-muted-foreground" />,
                                            },
                                            ...environments.map((env) => ({
                                                value: String(env.id),
                                                label: env.name,
                                                icon: <Layers className="size-4 text-muted-foreground" />,
                                            })),
                                        ]}
                                    />
                                </SheetField>
                            </div>
                        </SheetGroup>
                    )}
                </SettingsSheet>

                {/* 2. Ports */}
                {isApp && (
                    <SettingsSheet
                        title="Ports"
                        description="Expose additional container ports on the host"
                        icon={<Cable className="size-4" />}
                        meta={
                            ports.length > 0 ? (
                                <span className="rounded-full bg-muted px-2 py-0.5 font-mono text-[10px] text-muted-foreground">
                                    {ports.length}
                                </span>
                            ) : undefined
                        }
                    >
                        <FormErrors errors={errors} />
                        <SheetGroup title={editingPort ? 'Edit Port Mapping' : 'New Port Mapping'}>
                            <div className="grid grid-cols-2 gap-3">
                                <SheetField label="Published Port">
                                    <input
                                        type="number"
                                        value={pubPort}
                                        onChange={(e) => setPubPort(e.target.value)}
                                        placeholder="8080"
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                </SheetField>
                                <SheetField label="Target Port">
                                    <input
                                        type="number"
                                        value={targetPort}
                                        onChange={(e) => setTargetPort(e.target.value)}
                                        placeholder="3000"
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                </SheetField>
                                <SheetField label="Protocol">
                                    <SearchSelect
                                        aria-label="Protocol"
                                        value={protocol}
                                        onValueChange={setProtocol}
                                        options={[
                                            {
                                                value: 'TCP',
                                                label: 'TCP',
                                                icon: <Network className="size-4 text-muted-foreground" />,
                                            },
                                            {
                                                value: 'UDP',
                                                label: 'UDP',
                                                icon: <Radio className="size-4 text-muted-foreground" />,
                                            },
                                        ]}
                                    />
                                </SheetField>
                            </div>
                            <Button
                                type="button"
                                onClick={addPort}
                                disabled={savingPort}
                                className="mt-2 h-8 w-fit gap-1.5 text-xs"
                            >
                                {editingPort ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}{' '}
                                {editingPort ? 'Save Changes' : 'New Port'}
                            </Button>
                            {editingPort && (
                                <Button type="button" variant="ghost" onClick={cancelPortEdit} className="h-8 text-xs">
                                    Cancel
                                </Button>
                            )}
                        </SheetGroup>

                        <SheetGroup title="Configured Ports">
                            {ports.length === 0 ? (
                                <p className="text-xs text-muted-foreground">No extra ports published.</p>
                            ) : (
                                <div className="divide-y divide-border rounded-lg border border-border">
                                    {ports.map((p) => (
                                        <div key={p.id} className="flex items-center justify-between px-3 py-2 text-xs">
                                            <span className="font-mono text-foreground">
                                                {p.published_port} → {p.target_port} ({p.protocol})
                                            </span>
                                            <div className="flex shrink-0 items-center">
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    aria-label="Edit port"
                                                    onClick={() => editPort(p)}
                                                    className="size-7 shrink-0 text-muted-foreground"
                                                >
                                                    <Pencil className="size-3.5" />
                                                </Button>
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    onClick={() =>
                                                        router.delete(`/service-ports/${p.id}`, {
                                                            preserveScroll: true,
                                                            preserveState: true,
                                                        })
                                                    }
                                                    className="size-7 text-muted-foreground hover:text-destructive"
                                                >
                                                    <Trash2 className="size-3.5" />
                                                </Button>
                                            </div>
                                        </div>
                                    ))}
                                </div>
                            )}
                        </SheetGroup>
                    </SettingsSheet>
                )}

                {/* 3. Volumes & Mounts */}
                <SettingsSheet
                    title={isCompose ? 'Config Files' : 'Volumes & Mounts'}
                    description={
                        isCompose
                            ? 'Files written next to the stack on every deploy'
                            : 'Persistent storage volumes, host binds and config files'
                    }
                    icon={<HardDrive className="size-4" />}
                    meta={
                        mounts.length > 0 ? (
                            <span className="rounded-full bg-muted px-2 py-0.5 font-mono text-[10px] text-muted-foreground">
                                {mounts.length}
                            </span>
                        ) : undefined
                    }
                >
                    <FormErrors errors={errors} />
                    <SheetGroup title={editingMount ? 'Edit Mount' : 'New Mount'}>
                        <div className="flex flex-col gap-3">
                            {!isCompose && (
                                <SheetField label="Mount Type">
                                    <OptionSelect
                                        value={mountType}
                                        onChange={setMountType}
                                        options={[
                                            {
                                                value: 'volume',
                                                label: 'Named Volume',
                                                icon: <HardDrive className="size-4 text-muted-foreground" />,
                                            },
                                            {
                                                value: 'bind',
                                                label: 'Host Bind Path',
                                                icon: <Folder className="size-4 text-muted-foreground" />,
                                            },
                                            {
                                                value: 'file',
                                                label: 'Inline Config File',
                                                icon: <FileText className="size-4 text-muted-foreground" />,
                                            },
                                        ]}
                                    />
                                </SheetField>
                            )}
                            <SheetField
                                label={
                                    isCompose || mountType === 'file'
                                        ? 'File Name'
                                        : mountType === 'volume'
                                          ? 'Volume Name'
                                          : 'Host Path'
                                }
                                hint={
                                    isCompose
                                        ? `Mount it in the compose file from /opt/openoxide/compose/${service.id}/files/<name>.`
                                        : undefined
                                }
                            >
                                <input
                                    value={mountSource}
                                    onChange={(e) => setMountSource(e.target.value)}
                                    placeholder={
                                        isCompose || mountType === 'file'
                                            ? 'app.conf'
                                            : mountType === 'volume'
                                              ? 'app_data'
                                              : '/var/data'
                                    }
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                            {!isCompose && (
                                <SheetField label="Container Target Path">
                                    <input
                                        value={mountTarget}
                                        onChange={(e) => setMountTarget(e.target.value)}
                                        placeholder="/app/data"
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                </SheetField>
                            )}
                            {(isCompose || mountType === 'file') && (
                                <SheetField label="File Content">
                                    <textarea
                                        rows={4}
                                        value={mountContent}
                                        onChange={(e) => setMountContent(e.target.value)}
                                        className={cn(TEXTAREA_CLS, 'font-mono text-xs')}
                                    />
                                </SheetField>
                            )}
                            {!isCompose && (
                                <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                                    <Checkbox
                                        checked={mountReadOnly}
                                        onCheckedChange={(c) => setMountReadOnly(Boolean(c))}
                                    />
                                    Read-only mount
                                </label>
                            )}
                            <Button
                                type="button"
                                onClick={addMount}
                                disabled={savingMount}
                                className="h-8 w-fit gap-1.5 text-xs"
                            >
                                {editingMount ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}{' '}
                                {editingMount ? 'Save Changes' : 'New Mount'}
                            </Button>
                            {editingMount && (
                                <Button type="button" variant="ghost" onClick={cancelMountEdit} className="h-8 text-xs">
                                    Cancel
                                </Button>
                            )}
                        </div>
                    </SheetGroup>

                    <SheetGroup title="Configured Mounts">
                        {mounts.length === 0 ? (
                            <p className="text-xs text-muted-foreground">No volumes or mounts attached.</p>
                        ) : (
                            <div className="divide-y divide-border rounded-lg border border-border">
                                {mounts.map((m) => (
                                    <div
                                        key={m.id}
                                        className="flex items-center justify-between gap-2 px-3 py-2 text-xs"
                                    >
                                        <div className="min-w-0">
                                            <div className="truncate font-mono text-foreground">
                                                {m.source} → {m.target}
                                            </div>
                                            <div className="text-[11px] text-muted-foreground">
                                                {m.mount_type}
                                                {m.read_only ? ' · read-only' : ''}
                                            </div>
                                        </div>
                                        <div className="flex shrink-0 items-center">
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="icon"
                                                aria-label="Edit mount"
                                                onClick={() => editMount(m)}
                                                className="size-7 shrink-0 text-muted-foreground"
                                            >
                                                <Pencil className="size-3.5" />
                                            </Button>
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="icon"
                                                aria-label="Delete mount"
                                                onClick={() =>
                                                    confirm(
                                                        `Remove the mount at ${m.target}? It applies on the next deploy.`,
                                                    ) &&
                                                    router.delete(`/service-mounts/${m.id}`, {
                                                        preserveScroll: true,
                                                        preserveState: true,
                                                    })
                                                }
                                                className="size-7 shrink-0 text-muted-foreground hover:text-destructive"
                                            >
                                                <Trash2 className="size-3.5" />
                                            </Button>
                                        </div>
                                    </div>
                                ))}
                            </div>
                        )}
                    </SheetGroup>
                </SettingsSheet>

                {/* 4. Redirects */}
                {isApp && (
                    <SettingsSheet
                        title="Redirects"
                        description="Regex-based URL rewrites handled at the edge router"
                        icon={<ArrowRightLeft className="size-4" />}
                        meta={
                            redirects.length > 0 ? (
                                <span className="rounded-full bg-muted px-2 py-0.5 font-mono text-[10px] text-muted-foreground">
                                    {redirects.length}
                                </span>
                            ) : undefined
                        }
                    >
                        <FormErrors errors={errors} />
                        <SheetGroup title={editingRedirect ? 'Edit Redirect Rule' : 'New Redirect Rule'}>
                            <div className="flex flex-col gap-3">
                                <SheetField label="Regex Pattern">
                                    <input
                                        value={regex}
                                        onChange={(e) => setRegex(e.target.value)}
                                        placeholder="^/old/(.*)"
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                </SheetField>
                                <SheetField label="Replacement">
                                    <input
                                        value={replacement}
                                        onChange={(e) => setReplacement(e.target.value)}
                                        placeholder="/new/$1"
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                </SheetField>
                                <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                                    <Checkbox checked={permanent} onCheckedChange={(c) => setPermanent(Boolean(c))} />
                                    Permanent (301)
                                </label>
                                <Button
                                    type="button"
                                    onClick={addRedirect}
                                    disabled={savingRedirect}
                                    className="h-8 w-fit gap-1.5 text-xs"
                                >
                                    {editingRedirect ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}{' '}
                                    {editingRedirect ? 'Save Changes' : 'New Redirect'}
                                </Button>
                                {editingRedirect && (
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        onClick={cancelRedirectEdit}
                                        className="h-8 text-xs"
                                    >
                                        Cancel
                                    </Button>
                                )}
                            </div>
                        </SheetGroup>
                        <SheetGroup title="Active Redirects">
                            {redirects.length === 0 ? (
                                <p className="text-xs text-muted-foreground">No redirects configured.</p>
                            ) : (
                                <div className="divide-y divide-border rounded-lg border border-border">
                                    {redirects.map((r) => (
                                        <div
                                            key={r.id}
                                            className="flex items-center justify-between gap-2 px-3 py-2 text-xs"
                                        >
                                            <span className="truncate font-mono text-foreground">
                                                {r.regex} → {r.replacement} ({r.permanent ? '301' : '302'})
                                            </span>
                                            <div className="flex shrink-0 items-center">
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    aria-label="Edit redirect"
                                                    onClick={() => editRedirect(r)}
                                                    className="size-7 shrink-0 text-muted-foreground"
                                                >
                                                    <Pencil className="size-3.5" />
                                                </Button>
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    onClick={() =>
                                                        router.delete(`/service-redirects/${r.id}`, {
                                                            preserveScroll: true,
                                                            preserveState: true,
                                                        })
                                                    }
                                                    className="size-7 shrink-0 text-muted-foreground hover:text-destructive"
                                                >
                                                    <Trash2 className="size-3.5" />
                                                </Button>
                                            </div>
                                        </div>
                                    ))}
                                </div>
                            )}
                        </SheetGroup>
                    </SettingsSheet>
                )}

                {/* Basic auth */}
                {isApp && (
                    <SettingsSheet
                        title="Security"
                        description="HTTP basic auth on this application's domains"
                        icon={<Lock className="size-4" />}
                        meta={
                            securities.length > 0 ? (
                                <span className="rounded-full bg-muted px-2 py-0.5 font-mono text-[10px] text-muted-foreground">
                                    {securities.length}
                                </span>
                            ) : undefined
                        }
                    >
                        <FormErrors errors={errors} />
                        <SheetGroup title={editingUser ? 'Edit User' : 'New User'}>
                            <div className="grid gap-3 sm:grid-cols-2">
                                <SheetField label="Username">
                                    <input
                                        value={username}
                                        autoComplete="off"
                                        onChange={(e) => setUsername(e.target.value)}
                                        className={INPUT_CLS}
                                    />
                                </SheetField>
                                <SheetField label="Password">
                                    <input
                                        type="password"
                                        value={password}
                                        autoComplete="new-password"
                                        onChange={(e) => setPassword(e.target.value)}
                                        className={INPUT_CLS}
                                    />
                                </SheetField>
                            </div>
                            <Button
                                type="button"
                                onClick={addUser}
                                disabled={savingRuntime}
                                className="h-8 w-fit gap-1.5 text-xs"
                            >
                                {editingUser ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}{' '}
                                {editingUser ? 'Save Changes' : 'New User'}
                            </Button>
                            {editingUser && (
                                <Button type="button" variant="ghost" onClick={cancelUserEdit} className="h-8 text-xs">
                                    Cancel
                                </Button>
                            )}
                        </SheetGroup>
                        <SheetGroup title="Users">
                            {securities.length === 0 ? (
                                <p className="text-xs text-muted-foreground">No basic auth. Domains are public.</p>
                            ) : (
                                <div className="divide-y divide-border rounded-lg border border-border">
                                    {securities.map((user) => (
                                        <div
                                            key={user.id}
                                            className="flex items-center justify-between px-3 py-2 text-xs"
                                        >
                                            <span className="truncate font-mono text-foreground">{user.username}</span>
                                            <div className="flex shrink-0 items-center">
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    aria-label="Edit user"
                                                    onClick={() => editUser(user)}
                                                    className="size-7 shrink-0 text-muted-foreground"
                                                >
                                                    <Pencil className="size-3.5" />
                                                </Button>
                                                <Button
                                                    type="button"
                                                    variant="ghost"
                                                    size="icon"
                                                    aria-label={`Remove ${user.username}`}
                                                    onClick={() =>
                                                        router.delete(`/service-security/${user.id}`, {
                                                            preserveScroll: true,
                                                            preserveState: true,
                                                        })
                                                    }
                                                    className="size-7 shrink-0 text-muted-foreground hover:text-destructive"
                                                >
                                                    <Trash2 className="size-3.5" />
                                                </Button>
                                            </div>
                                        </div>
                                    ))}
                                </div>
                            )}
                        </SheetGroup>
                    </SettingsSheet>
                )}

                {/* Healthcheck, restart, logging, labels */}
                {isApp && (
                    <SettingsSheet
                        title="Container Settings"
                        description="Healthcheck, restart policy, stop grace period, logging and labels"
                        icon={<HeartPulse className="size-4" />}
                        footer={
                            <Button
                                type="button"
                                onClick={saveRuntime}
                                disabled={savingRuntime}
                                className="h-9 gap-1.5 px-4 text-sm"
                            >
                                {savingRuntime ? 'Saving...' : 'Save changes'}
                            </Button>
                        }
                    >
                        <FormErrors errors={errors} />
                        <SheetGroup title="Healthcheck">
                            <SheetField
                                label="Command"
                                hint="Run inside the container. Blank keeps the image's own check."
                            >
                                <input
                                    value={healthCommand}
                                    onChange={(e) => setHealthCommand(e.target.value)}
                                    placeholder="curl -f http://localhost:3000/health"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                            <div className="grid grid-cols-3 gap-3">
                                <SheetField label="Interval (s)">
                                    <input
                                        type="number"
                                        min={1}
                                        value={healthInterval}
                                        onChange={(e) => setHealthInterval(e.target.value)}
                                        className={INPUT_CLS}
                                    />
                                </SheetField>
                                <SheetField label="Timeout (s)">
                                    <input
                                        type="number"
                                        min={1}
                                        value={healthTimeout}
                                        onChange={(e) => setHealthTimeout(e.target.value)}
                                        className={INPUT_CLS}
                                    />
                                </SheetField>
                                <SheetField label="Retries">
                                    <input
                                        type="number"
                                        min={1}
                                        value={healthRetries}
                                        onChange={(e) => setHealthRetries(e.target.value)}
                                        className={INPUT_CLS}
                                    />
                                </SheetField>
                            </div>
                        </SheetGroup>
                        <SheetGroup title="Lifecycle & logging">
                            <SheetField label="Restart policy">
                                <OptionSelect
                                    value={restartPolicy}
                                    onChange={setRestartPolicy}
                                    options={RESTART_POLICIES}
                                />
                            </SheetField>
                            <SheetField label="Stop grace period (s)" hint="How long Docker waits before killing it.">
                                <input
                                    type="number"
                                    min={0}
                                    value={stopGrace}
                                    onChange={(e) => setStopGrace(e.target.value)}
                                    placeholder="10"
                                    className={INPUT_CLS}
                                />
                            </SheetField>
                            <SheetField label="Log driver">
                                <OptionSelect value={logDriver} onChange={setLogDriver} options={LOG_DRIVERS} />
                            </SheetField>
                        </SheetGroup>
                        <SheetGroup title="Labels">
                            <SheetField label="Container labels" hint="One name=value per line.">
                                <textarea
                                    rows={4}
                                    value={labels}
                                    onChange={(e) => setLabels(e.target.value)}
                                    className={cn(TEXTAREA_CLS, 'font-mono text-xs')}
                                />
                            </SheetField>
                        </SheetGroup>
                    </SettingsSheet>
                )}

                {/* Resources */}
                {!isCompose && (
                    <>
                        <SettingsSheet
                            title="Resources"
                            description="CPU and memory limits and memory reservation"
                            icon={<Cpu className="size-4" />}
                            footer={
                                <Button
                                    type="button"
                                    onClick={saveResources}
                                    disabled={savingResources}
                                    className="h-9 gap-1.5 px-4 text-sm"
                                >
                                    {savingResources ? 'Saving...' : 'Save changes'}
                                </Button>
                            }
                        >
                            <SheetGroup title="Resource Presets" description="Quick-fill CPU and memory limits.">
                                <div className="grid grid-cols-2 gap-2">
                                    {PRESETS.map((p) => {
                                        const selected = cpuLimit === p.cpu && memLimit === p.mem;
                                        return (
                                            <button
                                                key={p.id}
                                                type="button"
                                                onClick={() => {
                                                    setCpuLimit(p.cpu);
                                                    setMemLimit(p.mem);
                                                }}
                                                className={cn(
                                                    'flex flex-col rounded-lg border p-3 text-left transition-colors',
                                                    selected
                                                        ? 'border-primary/50 bg-primary/[0.08]'
                                                        : 'border-border/60 hover:bg-muted/30',
                                                )}
                                            >
                                                <div className="flex items-center justify-between">
                                                    <span className="text-xs font-semibold text-foreground">
                                                        {p.label}
                                                    </span>
                                                    {selected && <Check className="size-3.5 text-primary" />}
                                                </div>
                                                <span className="mt-1 font-mono text-[11px] text-muted-foreground">
                                                    {p.cpu} vCPU · {p.mem}
                                                </span>
                                            </button>
                                        );
                                    })}
                                </div>
                            </SheetGroup>

                            <FormErrors errors={errors} />
                            <SheetGroup title="Limits">
                                <div className="grid grid-cols-2 gap-3">
                                    <SheetField label="CPU Limit">
                                        <input
                                            value={cpuLimit}
                                            onChange={(e) => setCpuLimit(e.target.value)}
                                            placeholder="1.0"
                                            className={cn(INPUT_CLS, 'font-mono')}
                                        />
                                    </SheetField>
                                    <SheetField label="Memory Limit">
                                        <input
                                            value={memLimit}
                                            onChange={(e) => setMemLimit(e.target.value)}
                                            placeholder="512m"
                                            className={cn(INPUT_CLS, 'font-mono')}
                                        />
                                    </SheetField>
                                    <SheetField label="Memory Reservation">
                                        <input
                                            value={memRes}
                                            onChange={(e) => setMemRes(e.target.value)}
                                            placeholder="128m"
                                            className={cn(INPUT_CLS, 'font-mono')}
                                        />
                                    </SheetField>
                                </div>
                            </SheetGroup>
                        </SettingsSheet>
                    </>
                )}

                {/* Networks */}
                {!isCompose && (
                    <SettingsSheet
                        title="Networks"
                        description="Extra Docker networks this container joins"
                        icon={<Activity className="size-4" />}
                        footer={
                            <Button
                                type="button"
                                onClick={saveNetworks}
                                disabled={savingNetworks}
                                className="h-9 gap-1.5 px-4 text-sm"
                            >
                                {savingNetworks ? 'Saving...' : 'Save changes'}
                            </Button>
                        }
                    >
                        <FormErrors errors={errors} />
                        <SheetGroup title="Attached networks">
                            <SheetField
                                label="Custom networks"
                                hint="Comma-separated names of networks that already exist on the server."
                            >
                                <input
                                    value={customNetworks}
                                    onChange={(e) => setCustomNetworks(e.target.value)}
                                    placeholder="backend"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                        </SheetGroup>
                    </SettingsSheet>
                )}

                {/* Danger Zone */}
                <SettingsSheet
                    title="Danger Zone"
                    description="Deployment queue actions and permanent deletion"
                    icon={<AlertTriangle className="size-4 text-destructive" />}
                >
                    <div className="flex flex-col gap-4">
                        <div className="flex flex-col justify-between gap-3 rounded-xl bg-muted/20 p-4 sm:flex-row sm:items-center">
                            <div>
                                <p className="text-xs font-bold text-foreground">Clear Deployment History</p>
                                <p className="mt-0.5 text-[11px] text-muted-foreground">
                                    Remove all past build and deployment records for this service.
                                </p>
                            </div>
                            <Button
                                type="button"
                                variant="outline"
                                onClick={() => {
                                    if (!confirm('Clear deployment history? Past build logs are deleted.')) return;
                                    router.delete(`/services/${service.id}/deployments`, {
                                        preserveScroll: true,
                                    });
                                }}
                                className="h-8 shrink-0 px-3 text-xs"
                            >
                                Clear History
                            </Button>
                        </div>

                        <div className="flex flex-col justify-between gap-3 rounded-xl bg-destructive/5 p-4 sm:flex-row sm:items-center">
                            <div>
                                <p className="flex items-center gap-1.5 text-xs font-bold text-destructive">
                                    <Trash2 className="size-3.5" /> Delete {service.name}
                                </p>
                                <p className="mt-0.5 text-[11px] text-muted-foreground">
                                    Permanently delete this service, its domains, mounts, backups and deployment
                                    history. Its containers are removed from the server.
                                </p>
                                <label className="mt-2 flex items-center gap-2 text-[11px] text-muted-foreground">
                                    <Checkbox checked={removeData} onCheckedChange={(v) => setRemoveData(v === true)} />
                                    Also delete its data (database files and stack volumes)
                                </label>
                            </div>
                            {confirmDelete ? (
                                <div className="flex shrink-0 items-center gap-2">
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="sm"
                                        onClick={() => setConfirmDelete(false)}
                                        className="h-8 text-xs"
                                    >
                                        Cancel
                                    </Button>
                                    <Button
                                        type="button"
                                        variant="destructive"
                                        size="sm"
                                        onClick={() =>
                                            router.delete(
                                                `/services/${service.id}${removeData ? '?remove_volumes=true' : ''}`,
                                            )
                                        }
                                        className="h-8 text-xs"
                                    >
                                        Confirm Delete
                                    </Button>
                                </div>
                            ) : (
                                <Button
                                    type="button"
                                    variant="outline"
                                    onClick={() => setConfirmDelete(true)}
                                    className="h-8 shrink-0 border-destructive/40 px-3 text-xs font-semibold text-destructive hover:bg-destructive/10"
                                >
                                    Delete Service
                                </Button>
                            )}
                        </div>
                    </div>
                </SettingsSheet>
            </div>
        </div>
    );
}
