import { ServerOptionIcon } from '../OsLogo';
import { router } from '@inertiajs/react';
import { FileCode2, Server } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { deploymentTone, TONE_STYLE } from '../../lib/deployment-format';
import { ServerTerminalModal } from '../lazy';
import { terminalTarget } from '../shared/compose';
import { Button } from '../ui/button';
import { SearchSelect } from '../ui/search-select';
import { ArchitecturePreviewCard } from './ArchitecturePreviewCard';
import { DatabaseConnectionCard, WebhookCard } from './ConnectionCards';
import { HeaderActions } from './HeaderActions';
import { type ConfigSheet, ServiceConfigSheets } from './ServiceConfigSheets';
import { TerminalCard } from './TerminalCard';
import { loadSwarmTasks, taskSlot } from './swarm/api';
import { ScalePopover } from './swarm/ScalePopover';
import {
    type DeploymentItem,
    type GitProviderItem,
    type RegistryItem,
    type ScheduleItem,
    type ServerItem,
    type ServiceBackupItem,
    type ServiceDependency,
    type ServiceDetail,
    type ServiceDomainItem,
} from './types';

interface GeneralTabProps {
    service: ServiceDetail;
    servers: ServerItem[];
    gitProviders: GitProviderItem[];
    registries: RegistryItem[];
    domains: ServiceDomainItem[];
    schedules: ScheduleItem[];
    backups: ServiceBackupItem[];
    dependencies: ServiceDependency[];
    deployments: DeploymentItem[];
    isDeploying: boolean;
    onDeploy: () => void;
    onOpenArchitecture: () => void;
}

export function GeneralTab({
    service,
    servers,
    gitProviders,
    registries,
    domains,
    schedules,
    backups,
    dependencies,
    deployments,
    isDeploying,
    onDeploy,
    onOpenArchitecture,
}: GeneralTabProps) {
    const [showTerminal, setShowTerminal] = useState(false);
    const [terminalModalOpen, setTerminalModalOpen] = useState(false);
    const [sheet, setSheet] = useState<ConfigSheet | null>(null);

    const server = useMemo(() => servers.find((s) => s.id === service.server_id) ?? null, [servers, service.server_id]);
    const onSwarm = service.deploy_mode === 'swarm' && service.kind !== 'compose';
    const [terminalTasks, setTerminalTasks] = useState<{ id: string; label: string }[]>([]);

    // The replicas a shell can open in are read when the terminal is asked for.
    useEffect(() => {
        if (!onSwarm || !(terminalModalOpen || showTerminal)) return;
        void loadSwarmTasks(service.id).then((result) => {
            if (!result.ok) return;
            setTerminalTasks(
                result.data
                    .filter((task) => task.desired_state.toLowerCase() === 'running' && task.server_id)
                    .map((task) => ({ id: task.id, label: `${taskSlot(task)} · ${task.node}` })),
            );
        });
    }, [onSwarm, terminalModalOpen, showTerminal, service.id]);
    const swarmTarget = () => {
        const target = terminalTarget(service);
        return onSwarm ? { ...target, swarmTasks: terminalTasks } : target;
    };

    const openTerminal = () => {
        if (server) {
            setTerminalModalOpen(true);
        } else {
            setShowTerminal((v) => !v);
        }
    };

    return (
        <div className="flex flex-col gap-6 pb-2">
            {service.server_id === null && (
                <div className="flex flex-wrap items-center gap-3 rounded-lg border border-dashed p-4">
                    <Server className="size-5 shrink-0 text-muted-foreground" />
                    <div className="min-w-0 flex-1">
                        <p className="text-sm font-medium text-foreground">Pick a server</p>
                        <p className="text-xs text-muted-foreground">
                            {servers.length
                                ? 'This service needs a server to deploy.'
                                : 'Add a server on the Servers page, then pick it here.'}
                        </p>
                    </div>
                    {servers.length > 0 && (
                        <SearchSelect
                            searchable
                            aria-label="Server"
                            className="w-52"
                            searchPlaceholder="Search servers…"
                            placeholder="Select a server"
                            value=""
                            onValueChange={(id) =>
                                router.patch(
                                    `/services/${service.id}`,
                                    { server_id: Number(id) },
                                    { preserveScroll: true },
                                )
                            }
                            options={servers.map((s) => ({
                                value: String(s.id),
                                label: s.name,
                                detail: s.host,
                                icon: <ServerOptionIcon server={s} />,
                            }))}
                        />
                    )}
                </div>
            )}

            {service.kind === 'compose' && !service.compose_yaml?.trim() && !service.repo_url && (
                <div className="flex flex-wrap items-center gap-3 rounded-lg border border-dashed p-4">
                    <FileCode2 className="size-5 shrink-0 text-muted-foreground" />
                    <div className="min-w-0 flex-1">
                        <p className="text-sm font-medium text-foreground">Add your compose file</p>
                        <p className="text-xs text-muted-foreground">
                            This stack needs a docker-compose.yml to deploy.
                        </p>
                    </div>
                    <Button type="button" size="sm" onClick={() => setSheet('source')}>
                        Add docker-compose.yml
                    </Button>
                </div>
            )}

            {/* Production Architecture summary card */}
            <ArchitecturePreviewCard
                service={service}
                domains={domains}
                schedules={schedules}
                backups={backups}
                dependencies={dependencies}
                deployments={deployments}
                onOpenArchitecture={onOpenArchitecture}
                actions={
                    <>
                        {onSwarm && service.kind !== 'database' && (
                            <ScalePopover service={service} onScaled={() => router.reload()} />
                        )}
                        <HeaderActions
                            service={service}
                            isDeploying={isDeploying}
                            activeDeploymentId={deployments.find((d) => TONE_STYLE[deploymentTone(d.status)].pulse)?.id}
                            onDeploy={onDeploy}
                            onOpenTerminal={openTerminal}
                            onOpenEnv={() => setSheet('env')}
                            onOpenSource={service.kind !== 'database' ? () => setSheet('source') : undefined}
                            onOpenBuild={service.kind === 'app' ? () => setSheet('build') : undefined}
                            onOpenCredentials={service.kind === 'database' ? () => setSheet('source') : undefined}
                        />
                    </>
                }
            />

            {service.kind === 'database' && <DatabaseConnectionCard service={service} servers={servers} />}
            {service.kind !== 'database' &&
                service.repo_url &&
                service.source_type !== 'DOCKER' &&
                service.source_type !== 'RAW' && <WebhookCard key={service.id} service={service} />}

            {/* Container Terminal opened from header icon */}
            {showTerminal && <TerminalCard service={service} server={server} onClose={() => setShowTerminal(false)} />}
            <ServerTerminalModal
                server={terminalModalOpen ? server : null}
                container={swarmTarget()}
                onClose={() => {
                    setTerminalModalOpen(false);
                }}
            />

            {/* Configuration sheets opened from header icons */}
            <ServiceConfigSheets
                service={service}
                servers={servers}
                gitProviders={gitProviders}
                registries={registries}
                sheet={sheet}
                onClose={() => setSheet(null)}
            />
        </div>
    );
}
