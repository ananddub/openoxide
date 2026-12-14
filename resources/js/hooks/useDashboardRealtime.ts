import { router, usePage } from '@inertiajs/react';
import { echo, echoIsConfigured } from '@laravel/echo-react';
import { createContext, useEffect, useEffectEvent, useState } from 'react';

type Scope =
    | 'projects'
    | 'services'
    | 'deployments'
    | 'servers'
    | 'certificates'
    | 'tags'
    | 'ssh_keys'
    | 'git_providers'
    | 'vault_providers'
    | 'registries'
    | 'notifications'
    | 'schedules'
    | 'backups'
    | 'audit_logs'
    | 'settings';

interface Invalidation {
    scope: Scope;
    id?: number | null;
    project_id?: number | null;
    service_id?: number | null;
}

type PageScopes = Partial<Record<Scope, string[]>>;

const PAGE_SCOPES: Record<string, PageScopes> = {
    Projects: { projects: ['projects'], services: ['projects'], tags: ['tags', 'projects'] },
    ProjectShow: {
        projects: ['project', 'environments'],
        services: ['services'],
        deployments: ['services'],
        servers: ['servers'],
        git_providers: ['gitProviders'],
        registries: ['registries'],
        vault_providers: ['vaultProviders'],
    },
    ServiceShow: {
        projects: ['project', 'environments'],
        services: ['service', 'domains', 'ports', 'mounts', 'redirects'],
        deployments: ['deployments', 'service'],
        servers: ['servers', 'destinations'],
        git_providers: ['gitProviders'],
        registries: ['registries'],
        certificates: ['domains'],
        schedules: ['schedules'],
        backups: ['backups', 'backupRuns', 'destinations'],
    },
    Deployments: { deployments: ['deployments'], services: ['deployments'], projects: ['deployments'] },
    DeploymentShow: { deployments: ['deployment', 'done'], services: ['deployment'] },
    Servers: { servers: ['servers'], ssh_keys: ['sshKeys'] },
    Certificates: { certificates: ['certificates'], servers: ['servers'] },
    Tags: { tags: ['tags'] },
    SshKeys: { ssh_keys: ['keys'] },
    GitProviders: { git_providers: ['providers'] },
    Vault: { vault_providers: ['providers'] },
    Registry: { registries: ['registries'], servers: ['servers'] },
    Notifications: { notifications: ['channels'] },
    Schedules: { schedules: ['schedules'], services: ['services', 'schedules'], projects: ['services', 'schedules'] },
    Settings: { settings: ['user', 'auth'], audit_logs: ['auditLogs'] },
};

type TargetIds = {
    project?: number;
    service?: number;
    deployment?: number;
};

function matches(event: Invalidation, ids: TargetIds) {
    const projectId = event.project_id ?? (event.scope === 'projects' ? event.id : null);
    const serviceId = event.service_id ?? (event.scope === 'services' ? event.id : null);
    const deploymentId = event.scope === 'deployments' ? event.id : null;

    return (
        (ids.project == null || projectId == null || projectId === ids.project) &&
        (ids.service == null || serviceId == null || serviceId === ids.service) &&
        (ids.deployment == null || deploymentId == null || deploymentId === ids.deployment)
    );
}

interface DashboardProps {
    [key: string]: unknown;
    project?: { id: number };
    service?: { id: number };
    deployment?: { id: number; service_id: number; service?: { project_id: number } | null };
}

const DEBOUNCE_MS = 150;
const EVENT = '.dashboard.invalidated';

export const DashboardRealtimeConnected = createContext(false);

export function useDashboardRealtime(userId: number | undefined) {
    const { component, url, props } = usePage<DashboardProps>();
    const [subscribedUser, setSubscribedUser] = useState<number>();

    const getRefresh = useEffectEvent((event?: Invalidation) => {
        const scopes = PAGE_SCOPES[component];
        if (event?.scope === 'settings') return { url, only: scopes?.settings ?? ['auth'] };
        if (!scopes) return;

        const ids = {
            project: props.project?.id ?? props.deployment?.service?.project_id,
            service: props.service?.id ?? props.deployment?.service_id,
            deployment: props.deployment?.id,
        };
        if (event && !matches(event, ids)) return;

        const only = event ? scopes[event.scope] : Object.values(scopes).flat();
        if (Array.isArray(only) && only.length) return { url, only };
    });

    const getPageUrl = useEffectEvent(() => url);

    useEffect(() => {
        if (userId == null || !echoIsConfigured()) return;

        const client = echo<'reverb'>();
        const name = `user.${userId}`;
        const channel = client.private(name);
        let pending: { url: string; only: Set<string> } | undefined;
        let timer: ReturnType<typeof setTimeout> | undefined;
        let reloading = false;
        let active = true;

        function schedule() {
            if (!active || !pending || timer !== undefined || reloading) return;

            timer = setTimeout(() => {
                timer = undefined;
                const refresh = pending;
                pending = undefined;
                if (!refresh || refresh.url !== getPageUrl()) return;

                reloading = true;
                router.reload({
                    only: [...refresh.only],
                    onFinish: () => {
                        reloading = false;
                        schedule();
                    },
                });
            }, DEBOUNCE_MS);
        }

        function invalidate(event?: Invalidation) {
            if (!active) return;
            if (event?.scope === 'settings') window.dispatchEvent(new Event('dashboard:settings-invalidated'));
            const refresh = getRefresh(event);
            if (!refresh) return;

            if (pending?.url !== refresh.url) {
                pending = { url: refresh.url, only: new Set() };
            }
            for (const prop of refresh.only) pending.only.add(prop);
            schedule();
        }

        const unsubscribe = client.connector.onConnectionChange((status) => {
            if (status !== 'connected') setSubscribedUser(undefined);
        });
        channel.listen(EVENT, invalidate);
        channel.subscribed(() => {
            if (!active) return;
            setSubscribedUser(userId);
            // Subscription confirmation also fires after reconnect, once missed events can be recovered.
            invalidate();
        });
        channel.error(() => {
            if (active) setSubscribedUser(undefined);
        });

        return () => {
            active = false;
            clearTimeout(timer);
            unsubscribe();
            channel.stopListening(EVENT, invalidate);
            client.leaveChannel(`private-${name}`);
            setSubscribedUser(undefined);
        };
    }, [userId]);

    return userId != null && subscribedUser === userId;
}
