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
    FileCode2,
    Folder,
    HardDrive,
    HeartPulse,
    Layers,
    Lock,
    Network,
    Plus,
    Radio,
    RotateCw,
    Server,
    Settings2,
    Tag,
    Timer,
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
import { SwitchRow } from '../shared/SheetFields';
import { ItemList, ItemRow, SettingsSheet, SheetField } from './SettingsSheet';
import { NumberStepper, PresetChips } from './swarm/fields';
import { useSwarmOptions } from './swarm/useSwarmOptions';
import { ResourceChoices } from './swarm/SwarmSectionForms';
import {
    baseUpdatePayload,
    type EnvironmentItem,
    INPUT_CLS,
    isLibsql,
    type ServerItem,
    type ServiceDetail,
    type ServiceMountItem,
    type ServicePortItem,
    type ServiceRedirectItem,
    type ServiceSecurityItem,
    TEXTAREA_CLS,
} from './types';

const cpuValue = (raw: string) => (raw.trim() === '' || Number.isNaN(Number(raw)) ? undefined : Number(raw));

/** Docker-style memory string ("512m", "1g") to MiB; undefined when empty or unparseable. */
const memValue = (raw: string) => {
    const match = raw
        .trim()
        .toLowerCase()
        .match(/^(\d+(?:\.\d+)?)\s*(b|k|kb|ki|kib|m|mb|mi|mib|g|gb|gi|gib)?$/);
    if (!match) return undefined;
    const factor = { b: 1 / 1048576, k: 1 / 1024, m: 1, g: 1024 }[(match[2] ?? 'b')[0] as 'b' | 'k' | 'm' | 'g'];
    return Math.round(Number(match[1]) * factor * 1e6) / 1e6;
};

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
    const [customResources, setCustomResources] = useState(false);
    const resourcesPlan = customResources
        ? 'custom'
        : !cpuLimit && !memLimit && !memRes
          ? 'default'
          : (PRESETS.find((p) => p.cpu === cpuLimit && p.mem === memLimit && !memRes)?.id ?? 'custom');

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
        setCustomResources(false);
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
    const onSwarm = service.deploy_mode === 'swarm' && !isCompose && !isLibsql(service);
    const swarm = useSwarmOptions(
        service.id,
        onSwarm,
        service.kind === 'database' || mounts.some((mount) => mount.mount_type === 'volume'),
    );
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
                    <SheetField
                        label={isCompose ? (isStack ? 'Extra deploy flags' : 'Custom command') : 'Start command'}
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
                    {isApp && (
                        <SheetField label="Watch paths" hint="Comma-separated paths that trigger a rebuild on push.">
                            <input
                                placeholder="src, package.json"
                                value={watchPaths}
                                onChange={(e) => setWatchPaths(e.target.value)}
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                    {(isApp || isCompose) && (
                        <>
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
                            <SheetField
                                label="Environment"
                                hint={
                                    isCompose
                                        ? 'Changing the server does not stop containers on the old one.'
                                        : undefined
                                }
                            >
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
                        </>
                    )}
                    {isCompose && !isStack && (
                        <SwitchRow
                            label="Pull latest images"
                            hint="On every deploy. Ignored with a custom command."
                            checked={pullImages}
                            onChange={setPullImages}
                        />
                    )}
                    {isApp && (
                        <SwitchRow
                            label="Git submodules"
                            hint="Fetch submodules during the build."
                            checked={submodules}
                            onChange={setSubmodules}
                        />
                    )}
                    {(isApp || isCompose) && (
                        <SwitchRow
                            label="Auto-deploy"
                            hint="Deploy automatically on every push."
                            checked={autoDeploy}
                            onChange={setAutoDeploy}
                        />
                    )}
                </SettingsSheet>

                {/* 2. Ports. Swarm services publish through Endpoint & Ports instead. */}
                {isApp && !onSwarm && (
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
                        <div className="grid grid-cols-2 gap-3">
                            <SheetField label="Published port">
                                <NumberStepper
                                    label="Published port"
                                    min={1}
                                    max={65535}
                                    value={pubPort === '' ? undefined : Number(pubPort)}
                                    onChange={(n) => setPubPort(n === undefined ? '' : String(n))}
                                    placeholder="8080"
                                />
                                <PresetChips
                                    label="Published port presets"
                                    value={Number(pubPort) || undefined}
                                    presets={[{ value: 80 }, { value: 443 }, { value: 3000 }, { value: 8080 }]}
                                    onPick={(n) => setPubPort(String(n))}
                                />
                            </SheetField>
                            <SheetField label="Target port">
                                <NumberStepper
                                    label="Target port"
                                    min={1}
                                    max={65535}
                                    value={targetPort === '' ? undefined : Number(targetPort)}
                                    onChange={(n) => setTargetPort(n === undefined ? '' : String(n))}
                                    placeholder="3000"
                                />
                            </SheetField>
                        </div>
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
                        <div className="flex items-center gap-2">
                            <Button
                                type="button"
                                onClick={addPort}
                                disabled={savingPort}
                                className="h-8 gap-1.5 text-xs"
                            >
                                {editingPort ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}{' '}
                                {editingPort ? 'Save changes' : 'Add port'}
                            </Button>
                            {editingPort && (
                                <Button type="button" variant="ghost" onClick={cancelPortEdit} className="h-8 text-xs">
                                    Cancel
                                </Button>
                            )}
                        </div>
                        <ItemList label="Published ports" empty="No extra ports published." count={ports.length}>
                            {ports.map((p) => (
                                <ItemRow
                                    key={p.id}
                                    primary={`${p.published_port} → ${p.target_port}`}
                                    secondary={p.protocol}
                                    editLabel="Edit port"
                                    deleteLabel="Delete port"
                                    onEdit={() => editPort(p)}
                                    onDelete={() =>
                                        router.delete(`/service-ports/${p.id}`, {
                                            preserveScroll: true,
                                            preserveState: true,
                                        })
                                    }
                                />
                            ))}
                        </ItemList>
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
                    {!isCompose && (
                        <SheetField label="Mount type">
                            <OptionSelect
                                value={mountType}
                                onChange={setMountType}
                                options={[
                                    {
                                        value: 'volume',
                                        label: 'Named volume',
                                        icon: <HardDrive className="size-4 text-muted-foreground" />,
                                    },
                                    {
                                        value: 'bind',
                                        label: 'Host bind path',
                                        icon: <Folder className="size-4 text-muted-foreground" />,
                                    },
                                    {
                                        value: 'file',
                                        label: 'Inline config file',
                                        icon: <FileText className="size-4 text-muted-foreground" />,
                                    },
                                ]}
                            />
                        </SheetField>
                    )}
                    <SheetField
                        label={
                            isCompose || mountType === 'file'
                                ? 'File name'
                                : mountType === 'volume'
                                  ? 'Volume name'
                                  : 'Host path'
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
                        <SheetField label="Container path">
                            <input
                                value={mountTarget}
                                onChange={(e) => setMountTarget(e.target.value)}
                                placeholder="/app/data"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                    {(isCompose || mountType === 'file') && (
                        <SheetField label="File content">
                            <textarea
                                rows={4}
                                value={mountContent}
                                onChange={(e) => setMountContent(e.target.value)}
                                className={cn(TEXTAREA_CLS, 'font-mono text-xs')}
                            />
                        </SheetField>
                    )}
                    {!isCompose && (
                        <SwitchRow
                            label="Read-only"
                            hint="The container can read but not write."
                            checked={mountReadOnly}
                            onChange={setMountReadOnly}
                        />
                    )}
                    <div className="flex items-center gap-2">
                        <Button type="button" onClick={addMount} disabled={savingMount} className="h-8 gap-1.5 text-xs">
                            {editingMount ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}{' '}
                            {editingMount ? 'Save changes' : 'Add mount'}
                        </Button>
                        {editingMount && (
                            <Button type="button" variant="ghost" onClick={cancelMountEdit} className="h-8 text-xs">
                                Cancel
                            </Button>
                        )}
                    </div>
                    <ItemList
                        label={isCompose ? 'Files' : 'Mounts'}
                        empty={isCompose ? 'No config files yet.' : 'No volumes or mounts attached.'}
                        count={mounts.length}
                    >
                        {mounts.map((m) => (
                            <ItemRow
                                key={m.id}
                                primary={`${m.source} → ${m.target}`}
                                secondary={`${m.mount_type}${m.read_only ? ' · read-only' : ''}`}
                                editLabel="Edit mount"
                                deleteLabel="Delete mount"
                                onEdit={() => editMount(m)}
                                onDelete={() =>
                                    confirm(`Remove the mount at ${m.target}? It applies on the next deploy.`) &&
                                    router.delete(`/service-mounts/${m.id}`, {
                                        preserveScroll: true,
                                        preserveState: true,
                                    })
                                }
                            />
                        ))}
                    </ItemList>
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
                        <SheetField label="Regex pattern">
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
                        <SwitchRow
                            label="Permanent redirect"
                            hint="Respond with 301 instead of 302."
                            checked={permanent}
                            onChange={setPermanent}
                        />
                        <div className="flex items-center gap-2">
                            <Button
                                type="button"
                                onClick={addRedirect}
                                disabled={savingRedirect}
                                className="h-8 gap-1.5 text-xs"
                            >
                                {editingRedirect ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}{' '}
                                {editingRedirect ? 'Save changes' : 'Add redirect'}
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
                        <ItemList label="Redirects" empty="No redirects configured." count={redirects.length}>
                            {redirects.map((r) => (
                                <ItemRow
                                    key={r.id}
                                    primary={`${r.regex} → ${r.replacement}`}
                                    secondary={r.permanent ? '301 permanent' : '302 temporary'}
                                    editLabel="Edit redirect"
                                    deleteLabel="Delete redirect"
                                    onEdit={() => editRedirect(r)}
                                    onDelete={() =>
                                        router.delete(`/service-redirects/${r.id}`, {
                                            preserveScroll: true,
                                            preserveState: true,
                                        })
                                    }
                                />
                            ))}
                        </ItemList>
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
                        <SheetField label="Username">
                            <input
                                value={username}
                                autoComplete="off"
                                onChange={(e) => setUsername(e.target.value)}
                                className={INPUT_CLS}
                            />
                        </SheetField>
                        <SheetField
                            label="Password"
                            hint={editingUser ? 'Enter a new password to replace it.' : undefined}
                        >
                            <input
                                type="password"
                                value={password}
                                autoComplete="new-password"
                                onChange={(e) => setPassword(e.target.value)}
                                className={INPUT_CLS}
                            />
                        </SheetField>
                        <div className="flex items-center gap-2">
                            <Button
                                type="button"
                                onClick={addUser}
                                disabled={savingRuntime}
                                className="h-8 gap-1.5 text-xs"
                            >
                                {editingUser ? <Check className="size-3.5" /> : <Plus className="size-3.5" />}{' '}
                                {editingUser ? 'Save changes' : 'Add user'}
                            </Button>
                            {editingUser && (
                                <Button type="button" variant="ghost" onClick={cancelUserEdit} className="h-8 text-xs">
                                    Cancel
                                </Button>
                            )}
                        </div>
                        <ItemList label="Users" empty="No basic auth. Domains are public." count={securities.length}>
                            {securities.map((user) => (
                                <ItemRow
                                    key={user.id}
                                    primary={user.username}
                                    editLabel="Edit user"
                                    deleteLabel={`Remove ${user.username}`}
                                    onEdit={() => editUser(user)}
                                    onDelete={() =>
                                        router.delete(`/service-security/${user.id}`, {
                                            preserveScroll: true,
                                            preserveState: true,
                                        })
                                    }
                                />
                            ))}
                        </ItemList>
                    </SettingsSheet>
                )}

                {/* Resources */}
                {onSwarm && swarm.row('resources')}
                {!isCompose && !onSwarm && (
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
                            <FormErrors errors={errors} />
                            <div className="flex flex-col gap-4">
                                <ResourceChoices
                                    selected={resourcesPlan}
                                    choices={[
                                        ...PRESETS.map((p) => ({
                                            id: p.id,
                                            label: p.label,
                                            meta: `${p.cpu} vCPU · ${p.mem}`,
                                        })),
                                        { id: 'custom', label: 'Custom', meta: 'Set your own' },
                                        {
                                            id: 'default',
                                            label: 'No limits',
                                            meta: 'Server defaults',
                                        },
                                    ]}
                                    onSelect={(id) => {
                                        const preset = PRESETS.find((p) => p.id === id);
                                        setCustomResources(id === 'custom');
                                        if (id === 'custom') return;
                                        setCpuLimit(preset?.cpu ?? '');
                                        setMemLimit(preset?.mem ?? '');
                                        setMemRes('');
                                    }}
                                />
                                {resourcesPlan === 'custom' && (
                                    <div className="grid grid-cols-1 gap-4 border-t border-border/50 pt-4 sm:grid-cols-2">
                                        <SheetField label="CPU limit (cores)">
                                            <NumberStepper
                                                label="CPU limit (cores)"
                                                step={0.25}
                                                min={0}
                                                placeholder="0.5"
                                                value={cpuValue(cpuLimit)}
                                                onChange={(n) => setCpuLimit(n === undefined ? '' : String(n))}
                                            />
                                        </SheetField>
                                        <SheetField label="Memory limit (MiB)">
                                            <NumberStepper
                                                label="Memory limit (MiB)"
                                                step={64}
                                                min={6}
                                                placeholder="512"
                                                value={memValue(memLimit)}
                                                onChange={(n) => setMemLimit(n === undefined ? '' : `${n}m`)}
                                            />
                                        </SheetField>
                                        <SheetField label="Memory reservation (MiB)">
                                            <NumberStepper
                                                label="Memory reservation (MiB)"
                                                step={64}
                                                min={6}
                                                placeholder="128"
                                                value={memValue(memRes)}
                                                onChange={(n) => setMemRes(n === undefined ? '' : `${n}m`)}
                                            />
                                        </SheetField>
                                    </div>
                                )}
                            </div>
                        </SettingsSheet>
                    </>
                )}

                {/* Networks */}
                {onSwarm && swarm.row('networks')}
                {!isCompose && !onSwarm && (
                    <SettingsSheet
                        title="Network"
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
                    </SettingsSheet>
                )}

                {/* Container runtime settings: standalone containers use the forms below, Swarm services the Swarm-backed rows. */}
                {isApp && !onSwarm && (
                    <>
                        <SettingsSheet
                            title="Restart Policy"
                            description="When Docker restarts the container"
                            icon={<RotateCw className="size-4" />}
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
                            <SheetField label="Restart policy">
                                <OptionSelect
                                    value={restartPolicy}
                                    onChange={setRestartPolicy}
                                    options={RESTART_POLICIES}
                                />
                            </SheetField>
                        </SettingsSheet>
                        <SettingsSheet
                            title="Health Check"
                            description="Command and timings Docker uses to judge the container healthy"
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
                                <PresetChips
                                    label="Healthcheck presets"
                                    value={healthCommand}
                                    presets={[
                                        {
                                            value: `curl -f http://localhost:${service.port || 3000}/up || exit 1`,
                                            label: 'HTTP /up',
                                        },
                                        {
                                            value: `curl -f http://localhost:${service.port || 3000}/health || exit 1`,
                                            label: 'HTTP /health',
                                        },
                                        {
                                            value: 'redis-cli ping | grep -q PONG',
                                            label: 'Redis ping',
                                        },
                                        {
                                            value: 'pg_isready -U postgres',
                                            label: 'Postgres ready',
                                        },
                                        {
                                            value: `nc -z localhost ${service.port || 3000} || exit 1`,
                                            label: 'TCP port',
                                        },
                                    ]}
                                    onPick={setHealthCommand}
                                />
                            </SheetField>
                            <div className="grid grid-cols-3 gap-3">
                                <SheetField label="Interval (s)">
                                    <NumberStepper
                                        step={5}
                                        label="Interval (s)"
                                        min={1}
                                        max={3600}
                                        value={healthInterval === '' ? undefined : Number(healthInterval)}
                                        onChange={(n) => setHealthInterval(n === undefined ? '' : String(n))}
                                        placeholder=""
                                    />
                                </SheetField>
                                <SheetField label="Timeout (s)">
                                    <NumberStepper
                                        step={5}
                                        label="Timeout (s)"
                                        min={1}
                                        max={3600}
                                        value={healthTimeout === '' ? undefined : Number(healthTimeout)}
                                        onChange={(n) => setHealthTimeout(n === undefined ? '' : String(n))}
                                        placeholder=""
                                    />
                                </SheetField>
                                <SheetField label="Retries">
                                    <NumberStepper
                                        label="Retries"
                                        min={1}
                                        max={20}
                                        value={healthRetries === '' ? undefined : Number(healthRetries)}
                                        onChange={(n) => setHealthRetries(n === undefined ? '' : String(n))}
                                        placeholder=""
                                    />
                                </SheetField>
                            </div>
                        </SettingsSheet>
                        <SettingsSheet
                            title="Labels"
                            description="Name=value labels on the container"
                            icon={<Tag className="size-4" />}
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

                            <SheetField label="Labels" hint="One name=value per line.">
                                <textarea
                                    rows={4}
                                    value={labels}
                                    onChange={(e) => setLabels(e.target.value)}
                                    className={cn(TEXTAREA_CLS, 'font-mono text-xs')}
                                />
                            </SheetField>
                        </SettingsSheet>
                        <SettingsSheet
                            title="Log Driver"
                            description="Where container logs go"
                            icon={<FileCode2 className="size-4" />}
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
                            <SheetField label="Log driver">
                                <OptionSelect value={logDriver} onChange={setLogDriver} options={LOG_DRIVERS} />
                            </SheetField>
                        </SettingsSheet>
                        <SettingsSheet
                            title="Stop Grace Period"
                            description="How long Docker waits before killing the container"
                            icon={<Timer className="size-4" />}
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
                            <SheetField label="Seconds" hint="Wait between SIGTERM and SIGKILL.">
                                <NumberStepper
                                    label="Seconds"
                                    min={0}
                                    step={5}
                                    max={3600}
                                    value={stopGrace === '' ? undefined : Number(stopGrace)}
                                    onChange={(n) => setStopGrace(n === undefined ? '' : String(n))}
                                    placeholder="10"
                                />
                                <PresetChips
                                    label="Stop grace presets"
                                    value={stopGrace === '' ? undefined : Number(stopGrace)}
                                    presets={[10, 30, 60, 120].map((n) => ({
                                        value: n,
                                        label: `${n}s`,
                                    }))}
                                    onPick={(n) => setStopGrace(String(n))}
                                />
                            </SheetField>
                        </SettingsSheet>
                    </>
                )}
                {onSwarm && (
                    <>
                        {swarm.row('mode')}
                        {swarm.row('placement')}
                        {swarm.row('update_config')}
                        {swarm.row('rollback_config')}
                        {swarm.row('endpoint_spec')}
                        {swarm.row('restart_policy')}
                        {swarm.row('healthcheck')}
                        {swarm.row('labels')}
                        {swarm.row('log_driver')}
                        {swarm.row('ulimits')}
                        {swarm.row('stop_grace_period')}
                        {swarm.row('raw')}
                    </>
                )}
                {swarm.sheet}

                {/* Danger Zone */}
                <SettingsSheet
                    title="Danger Zone"
                    description="Deployment queue actions and permanent deletion"
                    icon={<AlertTriangle className="size-4 text-destructive" />}
                >
                    <section className="flex flex-col gap-3">
                        <h4 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">
                            Deployments
                        </h4>
                        <div className="flex items-center justify-between gap-4 rounded-xl border border-border bg-card p-4">
                            <div className="flex min-w-0 flex-col gap-1">
                                <p className="text-sm font-medium text-foreground">Clear deployment history</p>
                                <p className="text-[13px] leading-snug text-muted-foreground">
                                    Remove past build and deployment records, including their logs. The running service
                                    is not affected.
                                </p>
                            </div>
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                onClick={() => {
                                    if (!confirm('Clear deployment history? Past build logs are deleted.')) return;
                                    router.delete(`/services/${service.id}/deployments`, {
                                        preserveScroll: true,
                                    });
                                }}
                                className="shrink-0"
                            >
                                Clear history
                            </Button>
                        </div>
                    </section>

                    <section className="flex flex-col gap-3">
                        <h4 className="text-xs font-semibold tracking-wider text-destructive uppercase">
                            Delete service
                        </h4>
                        <div className="flex flex-col gap-4 rounded-xl border border-destructive/30 bg-destructive/5 p-4">
                            <div className="flex flex-col gap-1">
                                <p className="text-sm font-medium text-foreground">
                                    Delete <span className="font-mono">{service.name}</span>
                                </p>
                                <p className="text-[13px] leading-snug text-muted-foreground">
                                    Permanently removes this service, its domains, mounts, backups and deployment
                                    history. Its containers are removed from the server. This can’t be undone.
                                </p>
                            </div>

                            <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-border bg-card p-3">
                                <Checkbox
                                    checked={removeData}
                                    onCheckedChange={(v) => setRemoveData(v === true)}
                                    className="mt-0.5"
                                />
                                <span className="flex flex-col gap-0.5">
                                    <span className="text-[13px] font-medium text-foreground">
                                        Also delete its data
                                    </span>
                                    <span className="text-xs leading-snug text-muted-foreground">
                                        Database files and stack volumes are erased too. Leave off to keep them on the
                                        server.
                                    </span>
                                </span>
                            </label>

                            {confirmDelete ? (
                                <div className="flex flex-col gap-3 border-t border-destructive/20 pt-4">
                                    <p className="text-[13px] leading-snug font-medium text-destructive">
                                        {removeData
                                            ? 'This will delete the service and its data. Are you sure?'
                                            : 'This will delete the service. Its data stays on the server. Are you sure?'}
                                    </p>
                                    <div className="flex justify-end gap-2">
                                        <Button
                                            type="button"
                                            variant="outline"
                                            size="sm"
                                            onClick={() => setConfirmDelete(false)}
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
                                        >
                                            <Trash2 className="size-3.5" />
                                            Confirm delete
                                        </Button>
                                    </div>
                                </div>
                            ) : (
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="sm"
                                    onClick={() => setConfirmDelete(true)}
                                    className="w-full border-destructive/40 text-destructive hover:bg-destructive/10 hover:text-destructive"
                                >
                                    <Trash2 className="size-3.5" />
                                    Delete service
                                </Button>
                            )}
                        </div>
                    </section>
                </SettingsSheet>
            </div>
        </div>
    );
}
