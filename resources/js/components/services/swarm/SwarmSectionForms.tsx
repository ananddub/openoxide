import { ChevronDown, Plus, Trash2 } from 'lucide-react';
import { useState } from 'react';
import { cn } from '../../../lib/utils';
import { Button } from '../../ui/button';
import { Input } from '../../ui/input';
import { SearchSelect } from '../../ui/search-select';
import { SwitchRow } from '../../shared/SheetFields';
import { ConstraintBuilder } from './ConstraintBuilder';
import { DurationInput } from './DurationInput';
import {
    AddRow,
    EmptyNote,
    Field,
    FormGrid,
    FormSection,
    NumberStepper,
    OptionSelect,
    PresetChips,
    SegmentedField,
    RemoveButton,
    SelectField,
    Notice,
    RowError,
    compact,
} from './fields';
import { KeyValueEditor } from './KeyValueEditor';
import { PortsTable } from './PortsTable';
import {
    LOG_DRIVER_NAMES,
    type Healthcheck,
    type LogDriver,
    type ModeSettings,
    type NetworkAttachment,
    type Placement,
    type Resources,
    type RestartPolicy,
    type Ulimit,
    type UpdateConfig,
    type EndpointSpec,
    ULIMIT_NAMES,
} from './types';

export interface SectionProps<T> {
    value: T | undefined;
    onChange: (value: T | undefined) => void;
}

const MIB = 1024 ** 2;

const HEALTHCHECK_PRESETS = [
    { label: 'HTTP /up', command: 'curl -f http://localhost/up || exit 1' },
    {
        label: 'HTTP /health',
        command: 'curl -f http://localhost/health || exit 1',
    },
    { label: 'Redis ping', command: 'redis-cli ping | grep -q PONG' },
    { label: 'Postgres ready', command: 'pg_isready -U postgres' },
    { label: 'TCP :80', command: 'nc -z localhost 80 || exit 1' },
];

export function HealthcheckForm({ value = {}, onChange }: SectionProps<Healthcheck>) {
    const set = (patch: Partial<Healthcheck>) => onChange(compact({ ...value, ...patch }));
    const test = value.Test ?? [];
    const kind = test[0] ?? '';
    return (
        <div className="flex flex-col gap-4">
            <SelectField
                label="Test type"
                path="healthcheck.Test"
                hint="Leave on Default to inherit the image's check."
                value={kind || undefined}
                options={[
                    { value: 'CMD-SHELL', label: 'CMD-SHELL — run through /bin/sh -c' },
                    { value: 'CMD', label: 'CMD — run a binary directly' },
                    { value: 'NONE', label: 'NONE — disable the image check' },
                ]}
                onChange={(next) =>
                    set({
                        Test: next ? (next === 'NONE' ? ['NONE'] : [next, ...test.slice(1)]) : [],
                    })
                }
            />
            {(kind === 'CMD-SHELL' || kind === 'CMD') && (
                <SelectField
                    label="Preset"
                    hint="Optional: fill the command with a common check."
                    placeholder="Custom"
                    value={HEALTHCHECK_PRESETS.find((p) => kind === 'CMD-SHELL' && p.command === test[1])?.command}
                    options={HEALTHCHECK_PRESETS.map((p) => ({ value: p.command, label: p.label }))}
                    onChange={(command) => command && set({ Test: ['CMD-SHELL', command] })}
                />
            )}
            {kind && kind !== 'NONE' && (
                <Field
                    label="Command"
                    path="healthcheck.Test"
                    hint={kind === 'CMD' ? 'Arguments separated by spaces.' : 'Run through /bin/sh -c.'}
                >
                    <Input
                        aria-label="Command"
                        className="font-mono"
                        value={kind === 'CMD' ? test.slice(1).join(' ') : (test[1] ?? '')}
                        placeholder="curl -f http://localhost/ || exit 1"
                        onChange={(event) =>
                            set({
                                Test: [
                                    kind,
                                    ...(kind === 'CMD' ? event.target.value.split(' ') : [event.target.value]),
                                ],
                            })
                        }
                    />
                </Field>
            )}
            <FormGrid>
                <Field label="Interval" path="healthcheck.Interval" hint="Between checks, e.g. 30s. 0 inherits.">
                    <DurationInput
                        aria-label="Interval"
                        value={value.Interval}
                        onChange={(Interval) => set({ Interval })}
                        presets={['10s', '30s', '1m', '5m']}
                    />
                </Field>
                <Field label="Timeout" path="healthcheck.Timeout" hint="Per check. Minimum 1s.">
                    <DurationInput
                        aria-label="Timeout"
                        value={value.Timeout}
                        onChange={(Timeout) => set({ Timeout })}
                        placeholder="5"
                        presets={['3s', '5s', '10s', '30s']}
                    />
                </Field>
                <Field
                    label="Start period"
                    path="healthcheck.StartPeriod"
                    hint="Grace time for slow starters before failures count."
                >
                    <DurationInput
                        aria-label="Start period"
                        value={value.StartPeriod}
                        onChange={(StartPeriod) => set({ StartPeriod })}
                        placeholder="1"
                        presets={['0s', '30s', '1m', '2m']}
                    />
                </Field>
                <Field label="Retries" hint="Failures before unhealthy.">
                    <NumberStepper
                        label="Retries"
                        min={1}
                        max={20}
                        value={value.Retries}
                        onChange={(Retries) => set({ Retries })}
                        placeholder="3"
                    />
                </Field>
            </FormGrid>
        </div>
    );
}

export function RestartPolicyForm({ value = {}, onChange }: SectionProps<RestartPolicy>) {
    const set = (patch: Partial<RestartPolicy>) => onChange(compact({ ...value, ...patch }));
    return (
        <div className="flex flex-col gap-4">
            <SegmentedField
                label="Condition"
                path="restart_policy.Condition"
                hint="Unset uses the swarm default (always)."
                clearable
                value={value.Condition as 'any' | 'on-failure' | 'none' | undefined}
                options={[
                    {
                        value: 'any',
                        label: 'Always',
                        hint: 'any: restart whenever the task stops.',
                    },
                    {
                        value: 'on-failure',
                        label: 'On failure',
                        hint: 'on-failure: restart only after a non-zero exit.',
                    },
                    {
                        value: 'none',
                        label: 'Never',
                        hint: 'none: never restart the task.',
                    },
                ]}
                onChange={(Condition) =>
                    set({
                        Condition,
                        ...(Condition === 'on-failure' ? {} : { MaxAttempts: undefined }),
                    })
                }
            />
            <FormGrid>
                <Field label="Delay" path="restart_policy.Delay" hint="Wait between restart attempts.">
                    <DurationInput
                        aria-label="Delay"
                        value={value.Delay}
                        onChange={(Delay) => set({ Delay })}
                        placeholder="5"
                        presets={['0s', '5s', '10s', '30s']}
                    />
                </Field>
                <Field label="Window" hint="How long to wait before judging a restart successful.">
                    <DurationInput
                        aria-label="Window"
                        value={value.Window}
                        onChange={(Window) => set({ Window })}
                        placeholder="2"
                        presets={['0s', '30s', '1m', '2m', '5m']}
                    />
                </Field>
                {value.Condition === 'on-failure' && (
                    <Field label="Max attempts" path="restart_policy.MaxAttempts" hint="0 retries forever.">
                        <NumberStepper
                            label="Max attempts"
                            min={0}
                            value={value.MaxAttempts}
                            onChange={(MaxAttempts) => set({ MaxAttempts })}
                            placeholder="0"
                        />
                    </Field>
                )}
            </FormGrid>
        </div>
    );
}

const PLATFORMS = ['linux/amd64', 'linux/arm64', 'linux/arm/v7', 'windows/amd64'];

function platformOptions(platform: { OS: string; Architecture: string }) {
    const current = `${platform.OS}/${platform.Architecture}`;
    return [...new Set([...PLATFORMS, current])].map((value) => ({
        value,
        label: value,
    }));
}

export function PlacementForm({
    value = {},
    onChange,
    nodeLabels,
    nodeHostnames,
}: SectionProps<Placement> & {
    nodeLabels?: string[];
    nodeHostnames?: string[];
}) {
    const set = (patch: Partial<Placement>) => onChange(compact({ ...value, ...patch }));
    const preferences = value.Preferences ?? [];
    const platforms = value.Platforms ?? [];
    return (
        <div className="flex flex-col gap-6">
            <FormSection title="Constraints" hint="A node must match all of them.">
                <ConstraintBuilder
                    value={value.Constraints ?? []}
                    nodeLabels={nodeLabels}
                    nodeHostnames={nodeHostnames}
                    onChange={(Constraints) => set({ Constraints })}
                />
            </FormSection>

            <FormSection
                title="Spread preferences"
                hint="Spread tasks evenly across values of a label, e.g. node.labels.zone."
            >
                {preferences.length === 0 && <EmptyNote>No preferences. The scheduler picks freely.</EmptyNote>}
                {preferences.map((preference, index) => (
                    <div key={index} className="flex flex-col gap-1">
                        <div className="flex items-center gap-1.5">
                            <Input
                                aria-label={`Spread descriptor ${index + 1}`}
                                className="font-mono"
                                value={preference.Spread.SpreadDescriptor}
                                placeholder="node.labels.zone"
                                onChange={(event) =>
                                    set({
                                        Preferences: preferences.map((p, i) =>
                                            i === index ? { Spread: { SpreadDescriptor: event.target.value } } : p,
                                        ),
                                    })
                                }
                            />
                            <RemoveButton
                                label="Remove preference"
                                onClick={() =>
                                    set({
                                        Preferences: preferences.filter((_, i) => i !== index),
                                    })
                                }
                            />
                        </div>
                        <RowError path={`placement.Preferences[${index}].Spread.SpreadDescriptor`} />
                    </div>
                ))}
                <AddRow
                    label="Add preference"
                    presets={['node.labels.zone', 'node.labels.rack']}
                    showPresets={preferences.length === 0}
                    onAdd={() =>
                        set({
                            Preferences: [...preferences, { Spread: { SpreadDescriptor: '' } }],
                        })
                    }
                    onPreset={(SpreadDescriptor) =>
                        set({
                            Preferences: [...preferences, { Spread: { SpreadDescriptor } }],
                        })
                    }
                />
            </FormSection>

            <FormSection
                title="Max replicas per node"
                path="placement.MaxReplicas"
                hint="Leave empty for no limit. Handy to keep copies on different nodes."
            >
                <NumberStepper
                    label="Max replicas per node"
                    min={1}
                    placeholder="No limit"
                    value={value.MaxReplicas}
                    onChange={(MaxReplicas) => set({ MaxReplicas })}
                />
            </FormSection>

            <FormSection title="Platforms" hint="Restrict to node architecture and OS.">
                {platforms.length === 0 && <EmptyNote>No restriction. Any platform is eligible.</EmptyNote>}
                {platforms.map((platform, index) => (
                    <div key={index} className="flex flex-col gap-1">
                        <div className="flex items-center gap-1.5">
                            <SearchSelect
                                aria-label={`Platform ${index + 1}`}
                                searchable={false}
                                value={`${platform.OS}/${platform.Architecture}`}
                                options={platformOptions(platform)}
                                onValueChange={(next) => {
                                    const [OS, Architecture] = next.split('/');
                                    set({
                                        Platforms: platforms.map((p, i) => (i === index ? { OS, Architecture } : p)),
                                    });
                                }}
                            />
                            <RemoveButton
                                label="Remove platform"
                                onClick={() => set({ Platforms: platforms.filter((_, i) => i !== index) })}
                            />
                        </div>
                        <RowError path={`placement.Platforms[${index}].Architecture`} />
                        <RowError path={`placement.Platforms[${index}].OS`} />
                    </div>
                ))}
                <AddRow
                    label="Add platform"
                    presets={PLATFORMS.filter((p) => !platforms.some((x) => `${x.OS}/${x.Architecture}` === p))}
                    onAdd={() =>
                        set({
                            Platforms: [...platforms, { Architecture: 'amd64', OS: 'linux' }],
                        })
                    }
                    onPreset={(preset) => {
                        const [OS, Architecture] = preset.split('/');
                        set({ Platforms: [...platforms, { OS, Architecture }] });
                    }}
                />
            </FormSection>
        </div>
    );
}

/** Shared by Update Config and Rollback Config. */
export function UpdateConfigForm({
    value = {},
    onChange,
    section = 'update_config',
    pinnedToVolume = false,
}: SectionProps<UpdateConfig> & {
    /** Server error prefix: `update_config` or `rollback_config`. */
    section?: 'update_config' | 'rollback_config';
    /** The service keeps data on a volume, so two copies cannot run side by side. */
    pinnedToVolume?: boolean;
}) {
    const set = (patch: Partial<UpdateConfig>) => onChange(compact({ ...value, ...patch }));
    return (
        <div className="flex flex-col gap-4">
            <FormGrid>
                <Field label="Parallelism" path={`${section}.Parallelism`} hint="Tasks updated at once. 0 updates all.">
                    <NumberStepper
                        label="Parallelism"
                        min={0}
                        value={value.Parallelism}
                        onChange={(Parallelism) => set({ Parallelism })}
                        placeholder="1"
                    />
                </Field>
                <Field
                    label="Max failure ratio"
                    path={`${section}.MaxFailureRatio`}
                    hint={`Share of tasks allowed to fail, 0 to 1. ${Math.round((value.MaxFailureRatio ?? 0) * 100)}% tolerated.`}
                >
                    <NumberStepper
                        label="Max failure ratio"
                        min={0}
                        max={1}
                        step={0.1}
                        value={value.MaxFailureRatio}
                        onChange={(MaxFailureRatio) => set({ MaxFailureRatio })}
                        placeholder="0"
                    />
                </Field>
                <Field label="Delay" path={`${section}.Delay`} hint="Pause between batches.">
                    <DurationInput
                        aria-label="Delay"
                        value={value.Delay}
                        onChange={(Delay) => set({ Delay })}
                        placeholder="10"
                        presets={['0s', '5s', '10s', '30s', '1m']}
                    />
                </Field>
                <Field label="Monitor" path={`${section}.Monitor`} hint="Watch each batch for failures this long.">
                    <DurationInput
                        aria-label="Monitor"
                        value={value.Monitor}
                        onChange={(Monitor) => set({ Monitor })}
                        placeholder="30"
                        presets={['0s', '10s', '30s', '1m', '5m']}
                    />
                </Field>
            </FormGrid>
            <SegmentedField
                label="Order"
                path={`${section}.Order`}
                hint="Unset uses stop-first."
                clearable
                value={value.Order as 'start-first' | 'stop-first' | undefined}
                options={[
                    {
                        value: 'start-first',
                        label: 'Start first',
                        hint: 'Zero-downtime: start the new task before stopping the old one.',
                    },
                    {
                        value: 'stop-first',
                        label: 'Stop first',
                        hint: 'Stop the old task first. Use for exclusive ports or volumes.',
                    },
                ]}
                onChange={(Order) => set({ Order })}
            />
            <SegmentedField
                label="Failure action"
                path={`${section}.FailureAction`}
                hint="Unset uses pause."
                clearable
                value={value.FailureAction as 'rollback' | 'pause' | 'continue' | undefined}
                options={[
                    {
                        value: 'rollback',
                        label: 'Rollback',
                        hint: 'Revert to the previous version.',
                    },
                    {
                        value: 'pause',
                        label: 'Pause',
                        hint: 'Stop the update and wait for you.',
                    },
                    {
                        value: 'continue',
                        label: 'Continue',
                        hint: 'Ignore failures and keep going.',
                    },
                ]}
                onChange={(FailureAction) => set({ FailureAction })}
            />
            {value.Order === 'start-first' && pinnedToVolume && (
                <div className="sm:col-span-2">
                    <Notice>
                        This service keeps data on a volume. Starting a second copy first can corrupt a database or fail
                        to mount. Prefer Stop first.
                    </Notice>
                </div>
            )}
        </div>
    );
}

const MODE_OPTIONS: { id: keyof ModeSettings; label: string; hint: string }[] = [
    {
        id: 'Replicated',
        label: 'Replicated',
        hint: 'A fixed number of tasks spread over nodes.',
    },
    { id: 'Global', label: 'Global', hint: 'One task on every node.' },
    {
        id: 'ReplicatedJob',
        label: 'Replicated job',
        hint: 'Run to completion a number of times.',
    },
    {
        id: 'GlobalJob',
        label: 'Global job',
        hint: 'Run to completion once per node.',
    },
];

export function ModeForm({ value, onChange }: SectionProps<ModeSettings>) {
    const current = (Object.keys(value ?? {})[0] as keyof ModeSettings | undefined) ?? 'Replicated';
    const choose = (id: keyof ModeSettings) => {
        const next: ModeSettings =
            id === 'Replicated' ? { Replicated: {} } : id === 'ReplicatedJob' ? { ReplicatedJob: {} } : { [id]: {} };
        onChange(id === 'Replicated' && !value ? undefined : next);
    };
    return (
        <div className="flex flex-col gap-4">
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                {MODE_OPTIONS.map((option) => (
                    <button
                        key={option.id}
                        type="button"
                        aria-pressed={current === option.id}
                        onClick={() => choose(option.id)}
                        className={`cursor-pointer rounded-md border p-3 text-left transition-colors ${
                            current === option.id ? 'border-foreground/60 bg-accent' : 'border-border hover:bg-muted'
                        }`}
                    >
                        <div className="text-sm font-medium">{option.label}</div>
                        <div className="text-xs text-muted-foreground">{option.hint}</div>
                    </button>
                ))}
            </div>
            {current === 'Replicated' && (
                <Field label="Replicas" path="mode.Replicated.Replicas" hint="Overrides the service's replica count.">
                    <NumberStepper
                        label="Replicas"
                        min={0}
                        max={1000}
                        step={1}
                        placeholder="0"
                        value={value?.Replicated?.Replicas}
                        onChange={(Replicas) => onChange({ Replicated: compact({ Replicas }) ?? {} })}
                    />
                </Field>
            )}
            {current === 'ReplicatedJob' && (
                <FormGrid>
                    <Field
                        label="Max concurrent"
                        path="mode.ReplicatedJob.MaxConcurrent"
                        hint="Copies running at the same time."
                    >
                        <NumberStepper
                            label="Max concurrent"
                            min={1}
                            max={1000}
                            value={value?.ReplicatedJob?.MaxConcurrent}
                            onChange={(MaxConcurrent) =>
                                onChange({
                                    ReplicatedJob: compact({ ...value?.ReplicatedJob, MaxConcurrent }) ?? {},
                                })
                            }
                        />
                    </Field>
                    <Field
                        label="Total completions"
                        path="mode.ReplicatedJob.TotalCompletions"
                        hint="Successful runs before the job is done."
                    >
                        <NumberStepper
                            label="Total completions"
                            min={1}
                            max={1000}
                            value={value?.ReplicatedJob?.TotalCompletions}
                            onChange={(TotalCompletions) =>
                                onChange({
                                    ReplicatedJob: compact({ ...value?.ReplicatedJob, TotalCompletions }) ?? {},
                                })
                            }
                        />
                    </Field>
                </FormGrid>
            )}
            {(current === 'Global' || current === 'GlobalJob') && (
                <p className="text-[11px] text-muted-foreground">The replica count is ignored in this mode.</p>
            )}
            {(current === 'ReplicatedJob' || current === 'GlobalJob') && (
                <p className="text-xs text-muted-foreground">
                    Jobs cannot publish ports, never restart, and are not routed through Traefik.
                </p>
            )}
        </div>
    );
}

function NetworkRow({
    index,
    network,
    onChange,
    onRemove,
}: {
    index: number;
    network: NetworkAttachment;
    onChange: (patch: Partial<NetworkAttachment>) => void;
    onRemove: () => void;
}) {
    const extras = (network.Aliases?.length ?? 0) + Object.keys(network.DriverOpts ?? {}).length;
    const [open, setOpen] = useState(extras > 0);
    return (
        <li className="flex flex-col gap-2">
            <div className="flex items-center gap-1.5">
                <Input
                    aria-label={`Network ${index + 1}`}
                    className="font-mono"
                    value={network.Target}
                    placeholder="network name, e.g. backend"
                    onChange={(event) => onChange({ Target: event.target.value })}
                />
                <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    aria-expanded={open}
                    className="shrink-0 text-muted-foreground"
                    onClick={() => setOpen(!open)}
                >
                    Options
                    {extras > 0 && <span className="text-[11px] text-foreground">{extras}</span>}
                    <ChevronDown className={cn('transition-transform', open && 'rotate-180')} />
                </Button>
                <Button
                    type="button"
                    variant="ghost"
                    size="icon-sm"
                    aria-label="Remove network"
                    className="shrink-0 text-muted-foreground hover:text-destructive"
                    onClick={onRemove}
                >
                    <Trash2 />
                </Button>
            </div>
            <RowError path={`networks[${index}].Target`} />
            {open && (
                <div className="flex flex-col gap-3 border-l border-border pl-3">
                    <Field
                        label="Aliases"
                        path={`networks[${index}].Aliases`}
                        hint="Extra DNS names other services can use to reach this one on this network. Comma separated."
                    >
                        <Input
                            aria-label={`Aliases ${index + 1}`}
                            className="font-mono"
                            value={(network.Aliases ?? []).join(', ')}
                            placeholder="api, web"
                            onChange={(event) =>
                                onChange({
                                    Aliases: event.target.value
                                        .split(',')
                                        .map((alias) => alias.trim())
                                        .filter(Boolean),
                                })
                            }
                        />
                    </Field>
                    <Field
                        label="Driver options"
                        path={`networks[${index}].DriverOpts`}
                        hint="Advanced overlay driver settings. Most services need none."
                    >
                        <KeyValueEditor
                            value={network.DriverOpts}
                            onChange={(DriverOpts) => onChange({ DriverOpts })}
                            addLabel="Add option"
                        />
                    </Field>
                </div>
            )}
        </li>
    );
}

const NETWORK_SUGGESTIONS = ['backend', 'database', 'public'];

export function NetworksForm({
    value = [],
    onChange,
    detached = false,
    onDetachedChange,
    knownNetworks = [],
}: SectionProps<NetworkAttachment[]> & {
    /** Overlay networks already known to the cluster, offered as one-click attachments. */
    knownNetworks?: string[];
    detached?: boolean;
    onDetachedChange: (detached: boolean) => void;
}) {
    const set = (next: NetworkAttachment[]) => onChange(next.length ? next : undefined);
    const replace = (index: number, patch: Partial<NetworkAttachment>) =>
        set(value.map((network, i) => (i === index ? { ...network, ...patch } : network)));
    const attach = (Target = '') => set([...value, { Target }]);
    return (
        <div className="flex flex-col gap-6">
            <SwitchRow
                label="openoxide-swarm"
                hint="Default overlay. Traefik needs it to route traffic to this service."
                checked={!detached}
                onChange={(attached) => onDetachedChange(!attached)}
            />
            {detached && (
                <Notice>Detached from openoxide-swarm: Traefik can no longer route domains to this service.</Notice>
            )}

            <div className="flex flex-col gap-2">
                <span className="text-xs font-medium text-foreground">Additional networks</span>
                {value.length > 0 && (
                    <ul className="flex flex-col gap-3">
                        {value.map((network, index) => (
                            <NetworkRow
                                key={index}
                                index={index}
                                network={network}
                                onChange={(patch) => replace(index, patch)}
                                onRemove={() => set(value.filter((_, i) => i !== index))}
                            />
                        ))}
                    </ul>
                )}
                <div className="flex flex-wrap items-center gap-1.5">
                    <Button type="button" variant="outline" size="sm" onClick={() => attach()}>
                        <Plus /> Attach network
                    </Button>
                    {[...new Set([...knownNetworks, ...NETWORK_SUGGESTIONS])]
                        .filter((name) => !value.some((network) => network.Target === name))
                        .slice(0, 6)
                        .map((name) => (
                            <Button
                                key={name}
                                type="button"
                                variant="ghost"
                                size="sm"
                                className="font-mono text-muted-foreground"
                                onClick={() => attach(name)}
                            >
                                {name}
                            </Button>
                        ))}
                </div>
                <span className="text-[11px] leading-snug text-muted-foreground">
                    Attach an existing overlay network so this service can reach services in other stacks by name.
                    Typing a name that does not exist fails the deploy.
                </span>
            </div>
        </div>
    );
}

export function LabelsForm({ value, onChange }: SectionProps<Record<string, string>>) {
    return (
        <FormSection title="Service labels" path="labels" hint="The openoxide. and com.docker. prefixes are reserved.">
            {Object.keys(value ?? {}).length === 0 && <EmptyNote>No labels yet.</EmptyNote>}
            <KeyValueEditor value={value} onChange={onChange} keyPlaceholder="label" addLabel="Add label" />
        </FormSection>
    );
}

export function StopGracePeriodForm({ value, onChange }: SectionProps<number>) {
    return (
        <Field
            label="Stop grace period"
            path="stop_grace_period"
            hint="How long a task may shut down cleanly (SIGTERM) before it is killed (SIGKILL). Up to 1h."
        >
            <DurationInput
                aria-label="Stop grace period"
                value={value}
                onChange={onChange}
                placeholder="10"
                presets={['10s', '30s', '60s', '2m']}
            />
        </Field>
    );
}

export function EndpointSpecForm({ value = {}, onChange }: SectionProps<EndpointSpec>) {
    const set = (patch: Partial<EndpointSpec>) => onChange(compact({ ...value, ...patch }));
    const dnsrr = value.Mode === 'dnsrr';
    const ingressPorts = (value.Ports ?? []).some((port) => (port.PublishMode ?? 'ingress') === 'ingress');
    return (
        <div className="flex flex-col gap-6">
            <SelectField
                label="How traffic reaches the service"
                path="endpoint_spec.Mode"
                hint={
                    dnsrr
                        ? 'Each task gets its own DNS record; clients pick one. No built-in load balancing.'
                        : 'One stable virtual IP that load-balances across all tasks.'
                }
                placeholder="Load-balanced VIP (recommended)"
                value={value.Mode}
                options={[
                    { value: 'vip', label: 'Load-balanced VIP (recommended)' },
                    { value: 'dnsrr', label: 'Direct DNS round-robin' },
                ]}
                onChange={(Mode) =>
                    set({
                        Mode,
                        Ports:
                            Mode === 'dnsrr'
                                ? (value.Ports ?? []).map((port) => ({
                                      ...port,
                                      PublishMode: 'host',
                                  }))
                                : value.Ports,
                    })
                }
            />
            {dnsrr && (
                <Notice>
                    Direct DNS round-robin cannot use the ingress mesh, so published ports are limited to host mode
                    (served only by the node running the task).
                    {ingressPorts && ' Existing ingress ports were switched to host.'}
                </Notice>
            )}
            <FormSection
                title="Published ports"
                hint="Opens a port on the node itself. Leave empty to reach the service only through Traefik and your domains."
            >
                <PortsTable value={value.Ports ?? []} hostOnly={dnsrr} onChange={(Ports) => set({ Ports })} />
            </FormSection>
        </div>
    );
}

const LOG_OPTION_KEYS: Record<string, string[]> = {
    'json-file': ['max-size', 'max-file', 'compress', 'labels', 'tag'],
    local: ['max-size', 'max-file', 'compress'],
    journald: ['tag', 'labels'],
    syslog: ['syslog-address', 'tag', 'syslog-facility'],
    fluentd: ['fluentd-address', 'tag'],
    gelf: ['gelf-address', 'tag', 'labels'],
    loki: ['loki-url', 'loki-batch-size'],
    awslogs: ['awslogs-region', 'awslogs-group', 'awslogs-stream', 'tag'],
    splunk: ['splunk-url', 'splunk-token', 'splunk-source', 'tag'],
};

const LOG_OPTION_DEFAULTS: Record<string, string> = {
    'max-size': '10m',
    'max-file': '3',
    compress: 'true',
    tag: '{{.Name}}',
};

const LOG_ROTATION_PRESETS = [
    { size: '10m', files: '3' },
    { size: '50m', files: '5' },
    { size: '100m', files: '5' },
    { size: '200m', files: '10' },
];

export function LogDriverForm({ value, onChange }: SectionProps<LogDriver>) {
    const [version, setVersion] = useState(0);
    return (
        <div className="flex flex-col gap-4">
            <SelectField
                label="Driver"
                path="log_driver.Name"
                hint="Where container logs are written. Docker default keeps them on the node (json-file)."
                value={value?.Name}
                options={LOG_DRIVER_NAMES}
                placeholder="Docker default"
                onChange={(Name) => {
                    setVersion(version + 1);
                    onChange(Name ? { ...value, Name } : undefined);
                }}
            />
            {value && (value.Name === 'json-file' || value.Name === 'local') && (
                <FormSection title="Rotation" hint="One click sets max-size and max-file.">
                    <PresetChips
                        label="Log rotation presets"
                        value={`${value.Options?.['max-size'] ?? ''}/${value.Options?.['max-file'] ?? ''}`}
                        presets={LOG_ROTATION_PRESETS.map((preset) => ({
                            value: `${preset.size}/${preset.files}`,
                            label: `${preset.size} × ${preset.files}`,
                        }))}
                        onPick={(picked) => {
                            const [size, files] = picked.split('/');
                            setVersion(version + 1);
                            onChange({
                                Name: value.Name,
                                Options: {
                                    ...value.Options,
                                    'max-size': size,
                                    'max-file': files,
                                },
                            });
                        }}
                    />
                </FormSection>
            )}
            {value && (
                <Field label="Options" path="log_driver.Options" hint="Pick a known option below, or add your own key.">
                    <PresetChips
                        label="Log option keys"
                        value={undefined}
                        presets={(LOG_OPTION_KEYS[value.Name] ?? [])
                            .filter((key) => !(key in (value.Options ?? {})))
                            .map((key) => ({ value: key }))}
                        onPick={(key) => {
                            setVersion(version + 1);
                            onChange({
                                Name: value.Name,
                                Options: {
                                    ...value.Options,
                                    [key]: LOG_OPTION_DEFAULTS[key] ?? '',
                                },
                            });
                        }}
                    />
                    <KeyValueEditor
                        key={version}
                        value={value.Options}
                        keyPlaceholder="max-size"
                        valuePlaceholder="10m"
                        addLabel="Add option"
                        onChange={(Options) => onChange({ Name: value.Name, ...(Options ? { Options } : {}) })}
                    />
                </Field>
            )}
        </div>
    );
}

const ULIMIT_HINTS: Record<string, string> = {
    nofile: 'Open files and sockets. Raise to 65535 for busy web servers and databases.',
    nproc: 'Processes and threads. Raise for services that fork heavily.',
    memlock: 'Locked memory. -1 (unlimited) for Elasticsearch and similar.',
    core: 'Core dump size. 0 disables dumps.',
    stack: 'Stack size in bytes.',
    cpu: 'CPU seconds a process may use.',
    fsize: 'Largest file a process may write, in bytes.',
    as: 'Address space (virtual memory) in bytes.',
};

const ULIMIT_PRESETS: { label: string; ulimit: Ulimit }[] = [
    {
        label: 'nofile 65535',
        ulimit: { Name: 'nofile', Soft: 65535, Hard: 65535 },
    },
    { label: 'nproc 4096', ulimit: { Name: 'nproc', Soft: 4096, Hard: 4096 } },
    {
        label: 'memlock unlimited',
        ulimit: { Name: 'memlock', Soft: -1, Hard: -1 },
    },
];

export function UlimitsForm({ value = [], onChange }: SectionProps<Ulimit[]>) {
    const set = (next: Ulimit[]) => onChange(next.length ? next : undefined);
    const replace = (index: number, patch: Partial<Ulimit>) =>
        set(value.map((ulimit, i) => (i === index ? { ...ulimit, ...patch } : ulimit)));
    return (
        <FormSection
            title="Ulimits"
            hint="Per-process limits. -1 means unlimited. Soft is the active limit, hard is the ceiling it may be raised to."
        >
            {value.length === 0 && <EmptyNote>No ulimits. Docker defaults apply.</EmptyNote>}
            {value.map((ulimit, index) => (
                <div key={index} className="flex flex-col gap-2 rounded-md border border-border/60 p-3">
                    <div className="grid grid-cols-[minmax(0,1fr)_2rem] items-center gap-1.5">
                        <OptionSelect
                            label={`Ulimit ${index + 1}`}
                            value={ulimit.Name}
                            options={[...ULIMIT_NAMES]}
                            onChange={(Name) => replace(index, { Name })}
                        />
                        <RemoveButton label="Remove ulimit" onClick={() => set(value.filter((_, i) => i !== index))} />
                    </div>
                    <FormGrid>
                        <Field label="Soft">
                            <NumberStepper
                                label={`Soft ${index + 1}`}
                                min={-1}
                                step={ulimit.Soft >= 1024 ? 1024 : 1}
                                value={ulimit.Soft}
                                placeholder="soft"
                                onChange={(Soft) => replace(index, { Soft: Soft ?? 0 })}
                            />
                        </Field>
                        <Field label="Hard">
                            <NumberStepper
                                label={`Hard ${index + 1}`}
                                min={-1}
                                step={ulimit.Hard >= 1024 ? 1024 : 1}
                                value={ulimit.Hard}
                                placeholder="hard"
                                onChange={(Hard) => replace(index, { Hard: Hard ?? 0 })}
                            />
                        </Field>
                    </FormGrid>
                    {ULIMIT_HINTS[ulimit.Name] && (
                        <span className="text-[11px] leading-snug text-muted-foreground">
                            {ULIMIT_HINTS[ulimit.Name]}
                        </span>
                    )}
                    <RowError path={`ulimits[${index}].Name`} />
                </div>
            ))}
            <AddRow
                label="Add ulimit"
                presets={ULIMIT_PRESETS.filter((p) => !value.some((u) => u.Name === p.ulimit.Name)).map((p) => p.label)}
                showPresets
                onAdd={() => set([...value, { Name: 'nofile', Soft: 1024, Hard: 65536 }])}
                onPreset={(label) => {
                    const preset = ULIMIT_PRESETS.find((p) => p.label === label);
                    if (preset) set([...value, preset.ulimit]);
                }}
            />
        </FormSection>
    );
}

const RESOURCE_PRESETS = [
    {
        id: 'micro',
        label: 'Micro',
        cpu: 0.25,
        mib: 256,
        desc: 'Light workloads and background jobs.',
    },
    {
        id: 'small',
        label: 'Small',
        cpu: 0.5,
        mib: 512,
        desc: 'Most applications. Recommended.',
    },
    {
        id: 'medium',
        label: 'Medium',
        cpu: 1,
        mib: 1024,
        desc: 'Busy APIs and moderate traffic.',
    },
    {
        id: 'large',
        label: 'Large',
        cpu: 2,
        mib: 2048,
        desc: 'Heavy compute and high traffic.',
    },
];

export interface ResourceChoice {
    id: string;
    label: string;
    meta: string;
}

export function ResourceChoices({
    choices,
    selected,
    onSelect,
}: {
    choices: ResourceChoice[];
    selected: string;
    onSelect: (id: string) => void;
}) {
    return (
        <div role="radiogroup" aria-label="Resource plan" className="grid grid-cols-3 gap-2">
            {choices.map((choice) => {
                const active = choice.id === selected;
                return (
                    <button
                        key={choice.id}
                        type="button"
                        role="radio"
                        aria-checked={active}
                        onClick={() => onSelect(choice.id)}
                        className={cn(
                            'flex min-w-0 flex-col gap-0.5 rounded-lg border px-3 py-2 text-left transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/30',
                            active
                                ? 'border-primary/50 bg-primary/10 ring-1 ring-primary/30'
                                : 'border-border/60 bg-card hover:border-border hover:bg-muted/40',
                        )}
                    >
                        <span className="text-sm font-medium text-foreground">{choice.label}</span>
                        <span className="truncate text-[11px] text-muted-foreground tabular-nums">{choice.meta}</span>
                    </button>
                );
            })}
        </div>
    );
}

export function ResourcesForm({ value = {}, onChange }: SectionProps<Resources>) {
    const setSection = (section: 'Limits' | 'Reservations', patch: { NanoCPUs?: number; MemoryBytes?: number }) =>
        onChange(
            compact({
                ...value,
                [section]: compact({ ...value[section], ...patch }),
            }),
        );
    const cpus = (nano: number | undefined) => (nano === undefined ? undefined : nano / 1e9);
    const toNano = (cores: number | undefined) => (cores === undefined ? undefined : Math.round(cores * 1e9));
    const toMib = (bytes: number | undefined) => (bytes === undefined ? undefined : Math.round(bytes / MIB));
    const fromMib = (mib: number | undefined) => (mib === undefined ? undefined : mib * MIB);

    const limitCpu = cpus(value.Limits?.NanoCPUs);
    const limitMib = toMib(value.Limits?.MemoryBytes);
    const empty = limitCpu === undefined && limitMib === undefined && !value.Reservations;
    const matched = RESOURCE_PRESETS.find(
        (preset) => preset.cpu === limitCpu && preset.mib === limitMib && !value.Reservations,
    );
    const [custom, setCustom] = useState(false);
    const plan = custom ? 'custom' : empty ? 'default' : (matched?.id ?? 'custom');

    const choose = (id: string) => {
        if (id === 'custom') return setCustom(true);
        setCustom(false);
        const preset = RESOURCE_PRESETS.find((item) => item.id === id);
        onChange(
            preset
                ? {
                      Limits: {
                          NanoCPUs: toNano(preset.cpu),
                          MemoryBytes: fromMib(preset.mib),
                      },
                  }
                : undefined,
        );
    };

    const choices: ResourceChoice[] = [
        ...RESOURCE_PRESETS.map((p) => ({
            id: p.id,
            label: p.label,
            meta: `${p.cpu} vCPU · ${p.mib} MiB`,
        })),
        { id: 'custom', label: 'Custom', meta: 'Set your own' },
        { id: 'default', label: 'No limits', meta: 'Server defaults' },
    ];

    return (
        <div className="flex flex-col gap-4">
            <ResourceChoices choices={choices} selected={plan} onSelect={choose} />
            {plan === 'custom' && (
                <div className="flex flex-col gap-4 border-t border-border/50 pt-4">
                    {(['Limits', 'Reservations'] as const).map((section) => (
                        <FormGrid key={section}>
                            <Field
                                label={section === 'Limits' ? 'CPU limit (cores)' : 'CPU reservation (cores)'}
                                path={`resources.${section}.NanoCPUs`}
                                hint={
                                    section === 'Limits'
                                        ? 'Hard cap. 1 = one full core.'
                                        : 'Guaranteed share the scheduler sets aside.'
                                }
                            >
                                <NumberStepper
                                    label={section === 'Limits' ? 'CPU limit (cores)' : 'CPU reservation (cores)'}
                                    step={0.25}
                                    min={0}
                                    value={cpus(value[section]?.NanoCPUs)}
                                    onChange={(cores) => setSection(section, { NanoCPUs: toNano(cores) })}
                                    placeholder="0.5"
                                />
                            </Field>
                            <Field
                                label={section === 'Limits' ? 'Memory limit (MiB)' : 'Memory reservation (MiB)'}
                                path={`resources.${section}.MemoryBytes`}
                                hint={
                                    section === 'Limits'
                                        ? 'Hard cap; the task is killed above it. Min 6 MiB.'
                                        : 'Guaranteed memory. Min 6 MiB.'
                                }
                            >
                                <NumberStepper
                                    label={section === 'Limits' ? 'Memory limit (MiB)' : 'Memory reservation (MiB)'}
                                    step={64}
                                    min={6}
                                    value={toMib(value[section]?.MemoryBytes)}
                                    onChange={(mib) => setSection(section, { MemoryBytes: fromMib(mib) })}
                                    placeholder="512"
                                />
                            </Field>
                        </FormGrid>
                    ))}
                </div>
            )}
        </div>
    );
}
