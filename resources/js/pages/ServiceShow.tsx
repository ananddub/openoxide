import { Head, router } from '@inertiajs/react';
import {
    Archive,
    ChartColumn,
    Clock,
    Globe,
    HardDrive,
    type LucideIcon,
    Network,
    Layers,
    Rocket,
    ScrollText,
    Settings2,
    Wrench,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { AdvancedTab } from '../components/services/AdvancedTab';
import { AnalyticsTab } from '../components/services/AnalyticsTab';
import { ArchitectureTab } from '../components/services/ArchitectureTab';
import { BackupsTab } from '../components/services/BackupsTab';
import { ConfirmDialog } from '../components/ListKit';
import { DeploymentsTab } from '../components/services/DeploymentsTab';
import { DomainsTab } from '../components/services/DomainsTab';
import { GeneralTab } from '../components/services/GeneralTab';
import { LogsTab } from '../components/services/LogsTab';
import { SchedulesTab } from '../components/services/SchedulesTab';
import { SwarmTasksTab } from '../components/services/SwarmTasksTab';
import {
    type DeploymentItem,
    type DestinationItem,
    type EnvironmentItem,
    type GitProviderItem,
    type ProjectItem,
    type RegistryItem,
    type ScheduleItem,
    type ServerItem,
    type ServiceBackupItem,
    type ServiceBackupRunItem,
    type ServiceDependency,
    type ServiceDetail,
    type ServiceDomainItem,
    type ServiceMountItem,
    type ServicePortItem,
    type ServiceRedirectItem,
    type ServiceSecurityItem,
    type ServiceTabId,
    tabsForService,
} from '../components/services/types';
import { ContainerStatesContext } from '../components/services/containerStates';
import { liveStatus, sumUsage, useLiveContainers } from '../components/shared/liveContainers';
import { useDeploymentFallbackPolling } from '../hooks/useDeploymentFallbackPolling';
import { deploymentTone, serviceStatusForDeployment, TONE_STYLE } from '../lib/deployment-format';
import { setPageContext } from '../lib/pageContextNav';
import { requestId } from '../lib/requestId';
import { ServiceIcon } from '../components/shared/ServiceIcon';

interface ServiceShowProps {
    project: ProjectItem;
    service: ServiceDetail;
    environments: EnvironmentItem[];
    servers: ServerItem[];
    gitProviders: GitProviderItem[];
    registries: RegistryItem[];
    destinations: DestinationItem[];
    domains: ServiceDomainItem[];
    ports: ServicePortItem[];
    mounts: ServiceMountItem[];
    redirects: ServiceRedirectItem[];
    securities: ServiceSecurityItem[];
    backups: ServiceBackupItem[];
    backupRuns: ServiceBackupRunItem[];
    deployments: DeploymentItem[];
    schedules: ScheduleItem[];
    dependencies: ServiceDependency[];
}

const TAB_ICONS: Record<ServiceTabId, LucideIcon> = {
    General: Settings2,
    Architecture: Network,
    Domains: Globe,
    Deployments: Rocket,
    'Swarm Tasks': Layers,
    Schedules: Clock,
    Backups: Archive,
    'Volume Backups': HardDrive,
    Logs: ScrollText,
    Analytics: ChartColumn,
    Advanced: Wrench,
};

function readInitialTab(tabs: readonly ServiceTabId[]): ServiceTabId {
    if (typeof window === 'undefined') return 'General';
    const param = new URLSearchParams(window.location.search).get('tab');
    if (param && tabs.includes(param as ServiceTabId)) {
        return param as ServiceTabId;
    }
    return 'General';
}

export default function ServiceShow({
    project,
    service: loadedService,
    environments,
    servers,
    gitProviders,
    registries,
    destinations,
    domains,
    ports,
    mounts,
    redirects,
    securities,
    backups,
    backupRuns,
    deployments,
    schedules,
    dependencies: recordedDependencies,
}: ServiceShowProps) {
    const [deployRequestPending, setDeployRequestPending] = useState(false);
    const [confirmDeploy, setConfirmDeploy] = useState(false);
    const activeDeployment = deployments.find((item) => TONE_STYLE[deploymentTone(item.status)].pulse);
    const isDeploying = deployRequestPending || !!activeDeployment;
    useDeploymentFallbackPolling(!!activeDeployment, ['deployments', 'service']);

    const deploy = () => {
        if (isDeploying) return;
        setDeployRequestPending(true);
        router.post(
            `/services/${loadedService.id}/deploy`,
            { request_id: requestId() },
            {
                preserveScroll: true,
                onFinish: () => setDeployRequestPending(false),
            },
        );
    };

    const { containersFor, feeds } = useLiveContainers([
        loadedService.server_id,
        ...recordedDependencies.map((dependency) => dependency.server_id),
    ]);
    // Neighbours are judged by their own containers, the same source as this service, not by the recorded status.
    const dependencies = recordedDependencies.map((dependency) => ({
        ...dependency,
        status: liveStatus(
            dependency.status,
            containersFor({
                id: dependency.service_id,
                server_id: dependency.server_id,
            }),
        ) as ServiceDependency['status'],
    }));
    // Builds and failures only reach the recorded status, so keep it fresh while neighbours are shown.
    useEffect(() => {
        if (recordedDependencies.length === 0) return;
        const timer = setInterval(() => router.reload({ only: ['dependencies'] }), 10_000);
        return () => clearInterval(timer);
    }, [recordedDependencies.length]);
    const containers = containersFor(loadedService);
    const usage = containers && sumUsage(containers);
    // A running deploy explains the service better than its containers do.
    const deployStatus = activeDeployment ? serviceStatusForDeployment(activeDeployment.status) : null;
    const recordedService = deployStatus ? { ...loadedService, status: deployStatus } : loadedService;
    const latestFailed = !activeDeployment && deploymentTone(deployments[0]?.status) === 'failed';
    const settledStatus = liveStatus(loadedService.status, containers, !!activeDeployment);
    const service: ServiceDetail = containers
        ? {
              ...recordedService,
              // A failed latest deploy only outranks the containers when none of them is still serving.
              status: deployStatus ?? (latestFailed && settledStatus !== 'running' ? 'failed' : settledStatus),
              stats_cpu_percent: usage?.cpu_percent,
              stats_mem_used: usage?.mem_used,
              // The strip compares this with the configured limit, and Docker reports no cap as `0`.
              stats_mem_limit: usage?.mem_limit,
              stats_at: usage ? new Date().toISOString() : null,
          }
        : recordedService;
    const tabs = tabsForService(service);
    const [activeTab, setActiveTabState] = useState<ServiceTabId>(() => readInitialTab(tabs));

    const effectiveTab = tabs.includes(activeTab) ? activeTab : 'General';
    const fillsHeight = [
        'Domains',
        'Deployments',
        'Swarm Tasks',
        'Schedules',
        'Backups',
        'Volume Backups',
        'Logs',
        'Architecture',
    ].includes(effectiveTab);
    const fillClass = fillsHeight ? 'min-h-0 flex-1' : '';

    const setActiveTab = (next: ServiceTabId) => {
        setActiveTabState(next);
        if (typeof window !== 'undefined') {
            const url = new URL(window.location.href);
            if (next === 'General') {
                url.searchParams.delete('tab');
            } else {
                url.searchParams.set('tab', next);
            }
            window.history.replaceState({}, '', url.toString());
        }
    };

    useEffect(() => {
        if (!tabs.includes(activeTab)) {
            setActiveTabState('General');
        }
    }, [activeTab, tabs]);

    const contextLabel = service.kind === 'compose' ? 'Compose' : service.kind === 'database' ? 'Database' : 'Service';

    const tabsKey = tabs.join('|');
    useEffect(() => {
        setPageContext({
            label: contextLabel,
            backHref: `/projects/${project.id}`,
            items: tabs.map((tab) => ({
                id: tab,
                label: tab,
                icon: TAB_ICONS[tab] ?? Wrench,
            })),
            active: effectiveTab,
            breadcrumbs: [
                { label: 'Projects', href: '/projects' },
                { label: project.name, href: `/projects/${project.id}` },
                {
                    label: service.name,
                    icon: <ServiceIcon service={service} className="size-4" />,
                },
            ],
            onSelect: (id) => setActiveTab(id as ServiceTabId),
        });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [contextLabel, project.id, project.name, service, tabsKey, effectiveTab]);

    useEffect(() => () => setPageContext(null), []);

    return (
        <>
            <Head title={`${service.name} · ${project.name}`} />
            {feeds}
            <ContainerStatesContext value={containers}>
                <div className={`mx-auto flex w-full min-w-0 max-w-[1920px] flex-1 flex-col gap-6 ${fillClass}`}>
                    <div className={`flex flex-col ${fillsHeight ? 'min-h-0 flex-1' : ''}`}>
                        <div className={`flex min-w-0 flex-1 flex-col ${fillClass}`}>
                            {effectiveTab === 'General' && (
                                <GeneralTab
                                    service={service}
                                    servers={servers}
                                    gitProviders={gitProviders}
                                    registries={registries}
                                    domains={domains}
                                    schedules={schedules}
                                    backups={backups}
                                    dependencies={dependencies}
                                    deployments={deployments}
                                    isDeploying={isDeploying}
                                    onDeploy={deploy}
                                    onOpenArchitecture={() => setActiveTab('Architecture')}
                                />
                            )}
                            {effectiveTab === 'Architecture' && (
                                <ArchitectureTab
                                    service={service}
                                    dependencies={dependencies}
                                    domains={domains}
                                    schedules={schedules}
                                    backups={backups}
                                    servers={servers}
                                    gitProviders={gitProviders}
                                    registries={registries}
                                    destinations={destinations}
                                    mounts={mounts}
                                    onOpenLogs={() => setActiveTab('Logs')}
                                    dependencyContainers={(dependency) =>
                                        containersFor({
                                            id: dependency.service_id,
                                            server_id: dependency.server_id,
                                        })
                                    }
                                />
                            )}
                            {effectiveTab === 'Domains' && (
                                <DomainsTab service={service} domains={domains} servers={servers} />
                            )}
                            {effectiveTab === 'Deployments' && (
                                <DeploymentsTab
                                    service={service}
                                    deployments={deployments}
                                    activeDeployment={activeDeployment}
                                    isDeploying={isDeploying}
                                    onDeploy={() => setConfirmDeploy(true)}
                                />
                            )}
                            {(effectiveTab === 'Volume Backups' || effectiveTab === 'Backups') && (
                                <BackupsTab
                                    service={service}
                                    mounts={mounts}
                                    backups={backups}
                                    runs={backupRuns}
                                    destinations={destinations}
                                />
                            )}
                            {effectiveTab === 'Swarm Tasks' && <SwarmTasksTab service={service} servers={servers} />}
                            {effectiveTab === 'Logs' && <LogsTab service={service} />}
                            {effectiveTab === 'Analytics' && <AnalyticsTab service={service} />}
                            {effectiveTab === 'Schedules' && <SchedulesTab service={service} schedules={schedules} />}
                            {effectiveTab === 'Advanced' && (
                                <AdvancedTab
                                    service={service}
                                    environments={environments}
                                    servers={servers}
                                    ports={ports}
                                    mounts={mounts}
                                    redirects={redirects}
                                    securities={securities}
                                />
                            )}
                        </div>
                    </div>
                </div>
            </ContainerStatesContext>
            <ConfirmDialog
                open={confirmDeploy}
                onClose={() => setConfirmDeploy(false)}
                onConfirm={() => {
                    setConfirmDeploy(false);
                    deploy();
                }}
                title={`Deploy ${loadedService.name}?`}
                description="Starts a new deployment and may restart the running containers."
                confirmLabel="Deploy"
            />
        </>
    );
}
