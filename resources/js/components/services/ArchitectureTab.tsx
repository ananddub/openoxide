import { router } from '@inertiajs/react';
import { useState } from 'react';
import { ServiceIcon } from '../shared/ServiceIcon';
import type { LiveContainer } from '../shared/liveContainers';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { ServiceLogViewer } from './ServiceLogViewer';
import { ConfirmDialog, SectionHeader } from '../ListKit';
import { ArchitectureCanvas, ServerTerminalModal } from '../lazy';
import { terminalTarget } from '../shared/compose';
import type { CanvasNode } from './ArchitectureCanvas';
import { BackupSheet } from './BackupSheet';
import { DomainSheet } from './DomainSheet';
import { ScheduleSheet } from './ScheduleSheet';
import { buildsFromCode, type ConfigSheet, ServiceConfigSheets } from './ServiceConfigSheets';
import { type NodeAction, ServiceNodeSheet } from './ServiceNodeSheet';
import type {
    DestinationItem,
    GitProviderItem,
    RegistryItem,
    ScheduleItem,
    ServerItem,
    ServiceBackupItem,
    ServiceDependency,
    ServiceDetail,
    ServiceDomainItem,
    ServiceMountItem,
} from './types';

interface ArchitectureTabProps {
    service: ServiceDetail;
    dependencies: ServiceDependency[];
    domains: ServiceDomainItem[];
    schedules: ScheduleItem[];
    backups: ServiceBackupItem[];
    servers: ServerItem[];
    gitProviders: GitProviderItem[];
    registries: RegistryItem[];
    destinations: DestinationItem[];
    mounts: ServiceMountItem[];
    onOpenLogs: () => void;
    dependencyContainers: (dependency: ServiceDependency) => LiveContainer[] | null;
}

type Panel =
    | { type: 'service'; node: Extract<CanvasNode, { type: 'service' }> }
    | {
          type: 'domain';
          domain: ServiceDomainItem | null;
          composeService?: string;
      }
    | { type: 'cron'; schedule: ScheduleItem | null; composeService?: string }
    | { type: 'backup'; backup: ServiceBackupItem | null }
    | { type: 'config'; sheet: ConfigSheet }
    | { type: 'terminal'; composeService?: string }
    | { type: 'dependencyTerminal'; dependency: ServiceDependency }
    | { type: 'dependencyLogs'; dependency: ServiceDependency };

type DeleteTarget =
    | { type: 'domain'; id: number; name: string }
    | { type: 'cron'; id: number; name: string }
    | { type: 'backup'; id: number; name: string };

const DELETE_COPY: Record<DeleteTarget['type'], { title: (name: string) => string; description: string }> = {
    domain: {
        title: (name) => `Delete domain "${name}"?`,
        description: 'This domain will be removed from the service and its routing rules will stop.',
    },
    cron: {
        title: (name) => `Delete schedule "${name}"?`,
        description: 'This cron job will be removed permanently.',
    },
    backup: {
        title: (name) => `Delete backup "${name}"?`,
        description: 'This backup rule will be removed and scheduled backups for it will stop.',
    },
};

export function ArchitectureTab({
    service,
    dependencies,
    domains,
    schedules,
    backups,
    servers,
    gitProviders,
    registries,
    destinations,
    mounts,
    onOpenLogs,
    dependencyContainers,
}: ArchitectureTabProps) {
    const [panel, setPanel] = useState<Panel | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<DeleteTarget | null>(null);
    // The last panel of each kind stays rendered while its sheet animates closed.
    const [shown, setShown] = useState<{
        [K in Panel['type']]?: Extract<Panel, { type: K }>;
    }>({});
    const show = (next: Panel) => {
        setShown((current) => ({ ...current, [next.type]: next }));
        setPanel(next);
    };
    const close = () => setPanel(null);
    const onOpenChange = (open: boolean) => {
        if (!open) close();
    };

    const server = servers.find((s) => s.id === service.server_id) ?? null;
    const addDomain = (composeService?: string) => show({ type: 'domain', domain: null, composeService });
    const addSchedule = (composeService?: string) => show({ type: 'cron', schedule: null, composeService });
    const addBackup = () => show({ type: 'backup', backup: null });
    const openTerminal = (composeService?: string) => show({ type: 'terminal', composeService });

    const dependencyById = (serviceId: number) => dependencies.find((d) => d.service_id === serviceId);
    const openDependencyTerminal = (serviceId: number) => {
        const dependency = dependencyById(serviceId);
        if (dependency) show({ type: 'dependencyTerminal', dependency });
    };
    const openDependencyLogs = (serviceId: number) => {
        const dependency = dependencyById(serviceId);
        if (dependency) show({ type: 'dependencyLogs', dependency });
    };
    const terminalDependency = shown.dependencyTerminal?.dependency;
    const terminalDependencyServer = servers.find((s) => s.id === terminalDependency?.server_id) ?? null;
    const logsDependency = shown.dependencyLogs?.dependency;

    const selectNode = (node: CanvasNode) => {
        if (node.type === 'service') return show({ type: 'service', node });
        if (node.type === 'dependency') return router.visit(`/services/${node.serviceId}`);
        if (node.type === 'domain') {
            const domain = domains.find((d) => d.id === node.id);
            if (domain) show({ type: 'domain', domain });
        } else if (node.type === 'cron') {
            const schedule = schedules.find((s) => s.id === node.id);
            if (schedule) show({ type: 'cron', schedule });
        } else {
            const backup = backups.find((b) => b.id === node.id);
            if (backup) show({ type: 'backup', backup });
        }
    };

    const requestDeleteNode = (node: Extract<CanvasNode, { type: 'domain' | 'cron' | 'backup' }>) => {
        if (node.type === 'domain') {
            const domain = domains.find((d) => d.id === node.id);
            if (domain) setDeleteTarget({ type: 'domain', id: domain.id, name: domain.host });
        } else if (node.type === 'cron') {
            const schedule = schedules.find((s) => s.id === node.id);
            if (schedule) setDeleteTarget({ type: 'cron', id: schedule.id, name: schedule.name });
        } else {
            const backup = backups.find((b) => b.id === node.id);
            if (backup) setDeleteTarget({ type: 'backup', id: backup.id, name: backup.name });
        }
    };

    const confirmDeleteNode = () => {
        if (!deleteTarget) return;
        const endpoint =
            deleteTarget.type === 'domain'
                ? `/service-domains/${deleteTarget.id}`
                : deleteTarget.type === 'cron'
                  ? `/services/${service.id}/schedules/${deleteTarget.id}`
                  : `/service-backups/${deleteTarget.id}`;
        router.delete(endpoint, {
            preserveScroll: true,
            onSuccess: () => setDeleteTarget(null),
        });
    };

    const nodeActions = (composeService: string | null): NodeAction[] => {
        const target = composeService ?? undefined;
        const actions: NodeAction[] = [];
        if (server)
            actions.push({
                icon: 'terminal',
                label: 'Open Terminal',
                onClick: () => openTerminal(target),
            });
        actions.push({
            icon: 'logs',
            label: service.kind === 'compose' ? 'Stack Logs' : 'View Logs',
            onClick: onOpenLogs,
        });
        const config = (icon: 'env' | 'source' | 'build', label: string) =>
            actions.push({
                icon,
                label,
                onClick: () => show({ type: 'config', sheet: icon }),
            });
        config('env', 'Environment');
        config(
            'source',
            service.kind === 'database' ? 'Credentials' : service.kind === 'compose' ? 'Compose File' : 'Source',
        );
        if (service.kind === 'app' && !buildsFromCode(service)) config('build', 'Build');
        if (service.kind !== 'database') {
            actions.push({
                icon: 'domain',
                label: 'New Domain',
                onClick: () => addDomain(target),
            });
            actions.push({
                icon: 'schedule',
                label: 'New Schedule',
                onClick: () => addSchedule(target),
            });
        }
        actions.push({ icon: 'backup', label: 'New Backup', onClick: addBackup });
        return actions;
    };

    const description =
        service.kind === 'compose'
            ? "Live map of this stack's services, domains, volume backups and cron jobs. Click any node to view or edit it."
            : service.kind === 'database'
              ? (service.db_kind || '').toLowerCase() === 'redis'
                  ? 'Live map of the Redis service and its maintenance schedules.'
                  : 'Live map of this database, its volume backups and maintenance schedules. Click any node to view or edit it.'
              : "Live map of this application's service, domains, volume backups and cron jobs. Click any node to view or edit it.";

    return (
        <div className="flex min-h-0 w-full flex-1 animate-in flex-col gap-5 duration-200 fade-in">
            <SectionHeader title="Architecture" description={description} />

            <ArchitectureCanvas
                wrapperClassName="min-h-[420px] flex-1"
                service={service}
                domains={domains}
                schedules={schedules}
                backups={backups}
                dependencies={dependencies}
                onSelectNode={selectNode}
                onDeleteNode={requestDeleteNode}
                onAddDomain={addDomain}
                onAddSchedule={addSchedule}
                onAddBackup={addBackup}
                onOpenLogs={onOpenLogs}
                onOpenTerminal={server ? openTerminal : undefined}
                onOpenDependencyLogs={openDependencyLogs}
                onOpenDependencyTerminal={openDependencyTerminal}
            />

            <ServiceNodeSheet
                name={shown.service?.node.name ?? ''}
                image={shown.service?.node.image}
                composeService={shown.service?.node.composeService ?? null}
                stackStatus={service.status}
                actions={nodeActions(shown.service?.node.composeService ?? null)}
                open={panel?.type === 'service'}
                onOpenChange={onOpenChange}
            />
            <DomainSheet
                service={service}
                servers={servers}
                domain={shown.domain?.domain ?? null}
                defaultServiceName={shown.domain?.composeService}
                open={panel?.type === 'domain'}
                onOpenChange={onOpenChange}
            />
            <ScheduleSheet
                service={service}
                schedule={shown.cron?.schedule ?? null}
                defaultServiceName={shown.cron?.composeService}
                open={panel?.type === 'cron'}
                onOpenChange={onOpenChange}
            />
            <BackupSheet
                service={service}
                mounts={mounts}
                destinations={destinations}
                backup={shown.backup?.backup ?? null}
                open={panel?.type === 'backup'}
                onOpenChange={onOpenChange}
            />
            <ServiceConfigSheets
                service={service}
                servers={servers}
                gitProviders={gitProviders}
                registries={registries}
                sheet={panel?.type === 'config' ? panel.sheet : null}
                onClose={close}
            />
            <ServerTerminalModal
                server={panel?.type === 'terminal' ? server : null}
                container={terminalTarget(service, shown.terminal?.composeService)}
                onClose={close}
            />
            <ServerTerminalModal
                server={panel?.type === 'dependencyTerminal' ? terminalDependencyServer : null}
                container={
                    terminalDependency
                        ? {
                              ...terminalTarget({
                                  ...terminalDependency,
                                  id: terminalDependency.service_id,
                                  kind: terminalDependency.service_kind,
                              }),
                              composeServices: (dependencyContainers(terminalDependency) ?? []).flatMap((c) =>
                                  c.service ? [c.service] : [],
                              ),
                          }
                        : null
                }
                onClose={close}
            />
            <Sheet open={panel?.type === 'dependencyLogs'} onOpenChange={onOpenChange}>
                <SheetContent side="right" className="overflow-hidden p-0 sm:data-[side=right]:max-w-[920px]">
                    <SheetHeader className="gap-2.5 pr-14">
                        <SheetTitle className="flex items-center gap-2">
                            {logsDependency && (
                                <ServiceIcon
                                    service={{
                                        ...logsDependency,
                                        kind: logsDependency.service_kind,
                                    }}
                                />
                            )}
                            Container Logs — {logsDependency?.name}
                        </SheetTitle>
                        <SheetDescription>Recent docker logs fetched via SSH from the target server.</SheetDescription>
                    </SheetHeader>
                    {logsDependency && (
                        <ServiceLogViewer
                            key={logsDependency.service_id}
                            service={{
                                ...logsDependency,
                                id: logsDependency.service_id,
                                kind: logsDependency.service_kind,
                            }}
                            containers={dependencyContainers(logsDependency)}
                            className="flex-1"
                        />
                    )}
                </SheetContent>
            </Sheet>
            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                onConfirm={confirmDeleteNode}
                title={deleteTarget ? DELETE_COPY[deleteTarget.type].title(deleteTarget.name) : ''}
                description={deleteTarget ? DELETE_COPY[deleteTarget.type].description : ''}
                confirmLabel="Delete"
            />
        </div>
    );
}
