export type ServiceKind = 'app' | 'compose' | 'database';

export type ServiceTabId =
    | 'General'
    | 'Architecture'
    | 'Domains'
    | 'Deployments'
    | 'Swarm Tasks'
    | 'Volume Backups'
    | 'Backups'
    | 'Logs'
    | 'Analytics'
    | 'Schedules'
    | 'Advanced';

export const APP_TABS: readonly ServiceTabId[] = [
    'General',
    'Architecture',
    'Domains',
    'Deployments',
    'Volume Backups',
    'Logs',
    'Analytics',
    'Schedules',
    'Advanced',
];

export const COMPOSE_TABS: readonly ServiceTabId[] = [
    'General',
    'Architecture',
    'Domains',
    'Deployments',
    'Schedules',
    'Backups',
    'Logs',
    'Analytics',
    'Advanced',
];

export const DATABASE_TABS: readonly ServiceTabId[] = [
    'General',
    'Architecture',
    'Deployments',
    'Backups',
    'Logs',
    'Advanced',
];

/** libSQL always runs as a standalone container, as in Dokploy, even if its row says swarm. */
export function isLibsql(service: Pick<ServiceDetail, 'kind' | 'db_kind' | 'image'>): boolean {
    if (service.kind !== 'database') return false;
    return (service.db_kind || service.image || '').toLowerCase().includes('libsql');
}

export function tabsForService(service: ServiceDetail): readonly ServiceTabId[] {
    if (service.kind === 'compose') return COMPOSE_TABS;
    const tabs = service.kind === 'database' ? DATABASE_TABS : APP_TABS;
    if (service.deploy_mode !== 'swarm' || isLibsql(service)) return tabs;
    const at = tabs.indexOf('Deployments') + 1;
    return [...tabs.slice(0, at), 'Swarm Tasks', ...tabs.slice(at)];
}

export interface ProjectItem {
    id: number;
    name: string;
    slug: string;
    description: string | null;
}

export interface EnvironmentItem {
    id: number;
    project_id: number;
    name: string;
    description: string | null;
}

export interface ServerItem {
    id: number;
    name: string;
    host: string;
    port: number;
    username: string;
    status: string;
    is_local?: boolean | null;
    os_info?: string | null;
    /** Public IPv4 domains must point at; for the local host it is the panel's. */
    public_ip?: string | null;
    /** `manager` or `worker` once the server is in a Swarm. */
    swarm_role?: string | null;
    swarm_manager_server_id?: number | null;
}

export interface GitProviderItem {
    id: number;
    name: string;
    provider_type: string;
    account_login?: string | null;
    account_avatar_url?: string | null;
    account_url?: string | null;
    account_type?: string | null;
}

export interface RegistryItem {
    id: number;
    name: string;
    registry_url: string;
}

export interface DestinationItem {
    id: number;
    name: string;
    provider: string;
    bucket: string;
}

export interface ServiceDetail {
    id: number;
    analytics_enabled: boolean;
    project_id: number;
    environment_id: number | null;
    server_id: number | null;
    git_provider_id: number | null;
    ssh_key_id: number | null;
    registry_id: number | null;
    name: string;
    description: string | null;
    kind: ServiceKind;
    status: string;
    image: string | null;
    repo_url: string | null;
    branch: string;
    dockerfile_path: string | null;
    compose_yaml: string | null;
    compose_type: string | null;
    restart_policy: string | null;
    stop_grace_period: number | null;
    log_driver: string | null;
    container_labels: string | null;
    healthcheck_command: string | null;
    pull_images: boolean;
    template_id?: string | null;
    template_logo?: string | null;
    runtime?: string | null;
    cpu_limit: string | null;
    memory_limit: string | null;
    stats_cpu_percent?: number | null;
    stats_mem_used?: number | null;
    stats_mem_limit?: number | null;
    stats_at?: string | null;
    cpu_reservation: string | null;
    memory_reservation: string | null;
    replicas: number;
    /** `swarm` runs the service on the cluster; anything else, or absent, is one container. */
    deploy_mode?: 'standalone' | 'swarm';
    /** `SwarmSettings` as JSON text. */
    swarm_settings?: string | null;
    swarm_last_update_state?: string | null;
    swarm_image_digest?: string | null;
    db_kind: string | null;
    db_name: string | null;
    db_user: string | null;
    has_db_password: boolean;
    external_port: number | null;
    external_grpc_port: number | null;
    external_admin_port: number | null;
    sqld_node: 'primary' | 'replica' | 'standalone';
    sqld_primary_url: string | null;
    enable_namespaces: boolean;
    install_command: string | null;
    build_command: string | null;
    start_command: string | null;
    detected_framework: string | null;
    command_args: string | null;
    watch_paths: string | null;
    enable_submodules: boolean;
    auto_deploy: boolean;
    port: number;
    domain: string | null;
    has_env_vars: boolean;
    source_type: string | null;
    build_type: string | null;
    build_path: string | null;
    drop_archive_name: string | null;
    drop_archive_size: number | null;
    drop_build_path: string | null;
    docker_context_path: string | null;
    docker_build_stage: string | null;
    railpack_version: string | null;
    heroku_version: string | null;
    publish_directory: string | null;
    is_static_spa: boolean;
    randomize_names: boolean;
    randomize_suffix: string | null;
    custom_networks: string | null;
    detach_default_network: boolean;
    healthcheck_path: string | null;
    healthcheck_interval: number;
    healthcheck_timeout: number;
    healthcheck_retries: number;
    postgres_config: string | null;
    has_webhook_token: boolean;
    container_id: string | null;
    last_deployed_at: string | null;
    created_at: string;
    updated_at: string;
}

export interface ServiceDomainItem {
    id: number;
    service_id: number;
    host: string;
    path: string;
    port: number;
    https: boolean;
    certificate_type: string;
    strip_path: boolean;
    internal_path: string | null;
    custom_cert_resolver: string | null;
    custom_entrypoint: string | null;
    /** Comma-separated Traefik middleware references. */
    middlewares: string | null;
    service_name: string | null;
    created_at?: string;
    updated_at?: string;
}

export interface ServicePortItem {
    id: number;
    service_id: number;
    published_port: number;
    target_port: number;
    protocol: string;
    publish_mode: string;
}

export interface ServiceMountItem {
    id: number;
    service_id: number;
    mount_type: string;
    source: string;
    target: string;
    content: string | null;
    read_only: boolean;
}

export interface ServiceRedirectItem {
    id: number;
    service_id: number;
    regex: string;
    replacement: string;
    permanent: boolean;
}

export interface ServiceSecurityItem {
    id: number;
    service_id: number;
    username: string;
}

export interface ServiceBackupItem {
    id: number;
    service_id: number;
    destination_id: number | null;
    name: string;
    volume_name: string;
    prefix: string | null;
    file_name: string | null;
    database_name: string | null;
    compose_service: string | null;
    db_type: 'postgres' | 'mysql' | 'mariadb' | 'mongo' | null;
    db_user: string | null;
    cron_expression: string;
    keep_latest: number;
    turn_off: boolean;
    enabled: boolean;
    last_status: 'queued' | 'running' | 'succeeded' | 'failed' | null;
    last_run_at: string | null;
    last_output: string | null;
    last_object_key: string | null;
    created_at?: string;
    updated_at?: string;
}

export interface ServiceBackupRunItem {
    id: number;
    service_backup_id: number;
    operation: 'backup' | 'restore';
    status: 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled';
    destination_id: number | null;
    object_key: string | null;
    size_bytes: number | null;
    volume_name: string | null;
    database_name: string | null;
    pruned: boolean;
    output: string | null;
    started_at: string | null;
    finished_at: string | null;
    created_at: string;
}

export interface DeploymentItem {
    id: number;
    service_id: number;
    commit_sha: string | null;
    status: string;
    rollbackable: boolean;
    rollback_of_id: number | null;
    logs: string | null;
    started_at: string | null;
    finished_at: string | null;
    created_at: string;
}

export interface ScheduleItem {
    id: number;
    service_id: number | null;
    name: string;
    description: string | null;
    cron_expression: string;
    timezone: string | null;
    command: string;
    service_name: string | null;
    shell_type: 'sh' | 'bash';
    all_replicas?: boolean;
    enabled: boolean;
    last_status: string | null;
    last_output: string | null;
    last_run_at: string | null;
    created_at?: string;
    updated_at?: string;
}

export const INPUT_CLS =
    'flex h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50';
export const TEXTAREA_CLS =
    'flex w-full rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50';

export const SQLD_NODES = [
    { id: 'primary', label: 'Primary' },
    { id: 'replica', label: 'Replica' },
] as const;

export const SQLD_GRPC_PORT = 5001;
export const SQLD_ADMIN_PORT = 5000;

export function dbInternalPort(dbKind: string | null | undefined): number {
    switch ((dbKind || 'postgres').toLowerCase()) {
        case 'mysql':
        case 'mariadb':
            return 3306;
        case 'mongodb':
            return 27017;
        case 'redis':
            return 6379;
        case 'libsql':
            return 8080;
        default:
            return 5432;
    }
}

export function baseUpdatePayload(service: ServiceDetail) {
    return {
        environment_id: service.environment_id,
        server_id: service.server_id,
        name: service.name,
        description: service.description,
        kind: service.kind,
        image: service.image,
        repo_url: service.repo_url,
        branch: service.branch || 'main',
        dockerfile_path: service.dockerfile_path,
        compose_yaml: service.compose_yaml,
        compose_type: service.compose_type,
        cpu_limit: service.cpu_limit,
        memory_limit: service.memory_limit,
        db_kind: service.db_kind,
        db_name: service.db_name,
        db_user: service.db_user,
        git_provider_id: service.git_provider_id,
        ssh_key_id: service.ssh_key_id,
        registry_id: service.registry_id,
        install_command: service.install_command,
        build_command: service.build_command,
        start_command: service.start_command,
        auto_deploy: service.auto_deploy,
        port: service.port ?? 3000,
        domain: service.domain,
    };
}

export type DependencyKind = 'internal' | 'cross_vps';

/** A service this one calls (outgoing) or that calls it (incoming); only the env variable's name is known. */
export interface ServiceDependency {
    direction: 'outgoing' | 'incoming';
    kind: DependencyKind;
    env_key: string;
    protocol: string | null;
    port: number | null;
    service_id: number;
    name: string;
    status: string;
    server_id: number | null;
    server_name: string | null;
    service_kind: ServiceKind;
    db_kind: string | null;
    image: string | null;
    repo_url: string | null;
    template_id: string | null;
    template_logo: string | null;
    runtime: string | null;
    compose_yaml: string | null;
    compose_type: string | null;
    source_type: string | null;
    container_id: string | null;
}
