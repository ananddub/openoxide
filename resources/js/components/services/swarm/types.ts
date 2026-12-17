import schemaFixture from './settings.schema.json';

/** Mirrors `SwarmSettings` in `src/services/deploy/swarm/settings.rs` field for field. Durations are nanoseconds. */
export interface SwarmSettings {
    mode?: ModeSettings;
    placement?: Placement;
    update_config?: UpdateConfig;
    rollback_config?: UpdateConfig;
    restart_policy?: RestartPolicy;
    healthcheck?: Healthcheck;
    labels?: Record<string, string>;
    networks?: NetworkAttachment[];
    stop_grace_period?: number;
    endpoint_spec?: EndpointSpec;
    log_driver?: LogDriver;
    ulimits?: Ulimit[];
    resources?: Resources;
    pinned_node?: string;
    detach_default_network?: boolean;
}

/** Exactly one variant is set. */
export interface ModeSettings {
    Replicated?: { Replicas?: number };
    Global?: Record<string, never>;
    ReplicatedJob?: { MaxConcurrent?: number; TotalCompletions?: number };
    GlobalJob?: Record<string, never>;
}

export interface Placement {
    Constraints?: string[];
    Preferences?: { Spread: { SpreadDescriptor: string } }[];
    MaxReplicas?: number;
    Platforms?: { Architecture: string; OS: string }[];
}

export interface UpdateConfig {
    Parallelism?: number;
    Delay?: number;
    FailureAction?: string;
    Monitor?: number;
    MaxFailureRatio?: number;
    Order?: string;
}

export interface RestartPolicy {
    Condition?: string;
    Delay?: number;
    MaxAttempts?: number;
    Window?: number;
}

export interface Healthcheck {
    Test?: string[];
    Interval?: number;
    Timeout?: number;
    StartPeriod?: number;
    Retries?: number;
}

export interface NetworkAttachment {
    Target: string;
    Aliases?: string[];
    DriverOpts?: Record<string, string>;
}

export interface EndpointPort {
    Protocol?: string;
    TargetPort: number;
    PublishedPort?: number;
    PublishMode?: string;
}

export interface EndpointSpec {
    Mode?: string;
    Ports?: EndpointPort[];
}

export interface LogDriver {
    Name: string;
    Options?: Record<string, string>;
}

export interface Ulimit {
    Name: string;
    Soft: number;
    Hard: number;
}

export interface ResourceSpec {
    NanoCPUs?: number;
    MemoryBytes?: number;
}

export interface Resources {
    Limits?: ResourceSpec;
    Reservations?: ResourceSpec;
}

/** A fully populated example; `tests/swarm_settings.rs` checks its keys against the Rust struct. */
export const SWARM_SETTINGS_FIXTURE: SwarmSettings = schemaFixture;

export type SwarmSectionId =
    | 'healthcheck'
    | 'restart_policy'
    | 'placement'
    | 'update_config'
    | 'rollback_config'
    | 'mode'
    | 'networks'
    | 'labels'
    | 'stop_grace_period'
    | 'endpoint_spec'
    | 'log_driver'
    | 'ulimits'
    | 'resources';

/** Rows of the Advanced list. */
export const SWARM_SECTIONS: {
    id: SwarmSectionId;
    label: string;
    hint: string;
}[] = [
    {
        id: 'healthcheck',
        label: 'Health Check',
        hint: 'How Swarm decides a task is healthy.',
    },
    {
        id: 'restart_policy',
        label: 'Restart Policy',
        hint: 'When and how often failed tasks restart.',
    },
    {
        id: 'placement',
        label: 'Placement',
        hint: 'Which nodes may run this service.',
    },
    {
        id: 'update_config',
        label: 'Update Config',
        hint: 'How rolling updates proceed.',
    },
    {
        id: 'rollback_config',
        label: 'Rollback Config',
        hint: 'How a failed update is rolled back.',
    },
    { id: 'mode', label: 'Replicas & Mode', hint: 'Replicated, global or job.' },
    {
        id: 'networks',
        label: 'Network',
        hint: 'Extra overlay networks to attach.',
    },
    { id: 'labels', label: 'Labels', hint: 'Service-level labels.' },
    {
        id: 'stop_grace_period',
        label: 'Stop Grace Period',
        hint: 'Time to wait before killing a task.',
    },
    {
        id: 'endpoint_spec',
        label: 'Endpoint & Ports',
        hint: 'Load-balanced VIP or DNS round-robin, and node ports.',
    },
    { id: 'log_driver', label: 'Log Driver', hint: 'Where container logs go.' },
    { id: 'ulimits', label: 'Ulimits', hint: 'Per-process resource limits.' },
    {
        id: 'resources',
        label: 'Resources',
        hint: 'CPU and memory limits and reservations.',
    },
];

export const ULIMIT_NAMES = [
    'core',
    'cpu',
    'data',
    'fsize',
    'locks',
    'memlock',
    'msgqueue',
    'nice',
    'nofile',
    'nproc',
    'rss',
    'rtprio',
    'rttime',
    'sigpending',
    'stack',
    'as',
];

export const LOG_DRIVER_NAMES = [
    'json-file',
    'local',
    'journald',
    'syslog',
    'none',
    'gelf',
    'fluentd',
    'loki',
    'awslogs',
    'splunk',
];

export function sectionHasValue(settings: SwarmSettings, id: SwarmSectionId): boolean {
    const value = settings[id];
    if (value === undefined || value === null) return false;
    if (Array.isArray(value)) return value.length > 0;
    if (typeof value === 'object') return Object.keys(value).length > 0;
    return true;
}

/** What a Swarm service's placement and replica count look like on a card: `×3 · node.role==worker`. */
export function swarmBadge(service: { replicas: number; swarm_settings?: string | null }): {
    replicas: string;
    placement: string;
} {
    let settings: SwarmSettings = {};
    try {
        settings = service.swarm_settings ? (JSON.parse(service.swarm_settings) as SwarmSettings) : {};
    } catch {
        // An unreadable value is reported by the settings sheet; the card just shows defaults.
    }
    const mode = settings.mode;
    const replicas = mode?.Global || mode?.GlobalJob ? 'global' : `×${mode?.Replicated?.Replicas ?? service.replicas}`;
    const placement = settings.placement?.Constraints?.length
        ? settings.placement.Constraints.join(' & ')
        : settings.pinned_node
          ? `@${settings.pinned_node}`
          : 'any node';
    return { replicas, placement };
}
