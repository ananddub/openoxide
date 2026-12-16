import { Head, router } from '@inertiajs/react';
import { Loader2, RefreshCw } from 'lucide-react';
import { useContext, useEffect } from 'react';
import { SectionHeader } from '../components/ListKit';
import { CancelDeploymentButton } from '../components/services/CancelDeploymentButton';
import { LogViewer } from '../components/services/LogViewer';
import { Button } from '../components/ui/button';
import { DashboardRealtimeConnected } from '../hooks/useDashboardRealtime';
import { useDeploymentLogs } from '../hooks/useDeploymentFallbackPolling';
import { setPageContext } from '../lib/pageContextNav';
import { deploymentTone, TONE_STYLE } from '../lib/deployment-format';
import { ServiceIcon, type ServiceIconSource } from '../components/shared/ServiceIcon';

type DeploymentStatus = 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled';

interface Deployment {
    id: number;
    service_id: number;
    status: DeploymentStatus;
    logs?: string | null;
    started_at?: string | null;
    finished_at?: string | null;
    service?: (ServiceIconSource & { id: number; project_id: number; name: string }) | null;
}

export default function DeploymentShow({ deployment, done }: { deployment: Deployment; done: boolean }) {
    const deploymentTitle = `Deployment #${deployment.id}`;
    const connected = useContext(DashboardRealtimeConnected);
    const logs = useDeploymentLogs(deployment, !done, () => router.reload({ only: ['deployment', 'done'] }));

    useEffect(() => {
        setPageContext({ breadcrumbs: [{ label: 'Deployments', href: '/deployments' }, { label: deploymentTitle }] });
        return () => setPageContext(null);
    }, [deploymentTitle]);

    return (
        <>
            <Head title={deploymentTitle} />
            <SectionHeader
                title={
                    <span className="flex items-center gap-2.5">
                        <ServiceIcon service={deployment.service ?? { kind: 'app' }} />
                        <span>{deployment.service?.name ?? `Service #${deployment.service_id}`}</span>
                        {(() => {
                            const pillClass = `rounded-full border px-2.5 py-0.5 font-mono text-[11px] uppercase ${TONE_STYLE[deploymentTone(deployment.status)].pill}`;
                            return done ? (
                                <span className={pillClass}>{deployment.status}</span>
                            ) : (
                                <CancelDeploymentButton id={deployment.id} className={pillClass}>
                                    {deployment.status}
                                </CancelDeploymentButton>
                            );
                        })()}
                    </span>
                }
                description={`Operation #${deployment.id}${deployment.started_at ? ` · Started ${deployment.started_at}` : ''}${deployment.finished_at ? ` · Finished ${deployment.finished_at}` : ''}`}
                action={
                    <>
                        <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            onClick={() => router.reload({ only: ['deployment', 'done'] })}
                        >
                            {done ? <RefreshCw className="size-3.5" /> : <Loader2 className="size-3.5 animate-spin" />}
                            {done ? 'Refresh' : connected ? 'Live updates' : 'Live polling...'}
                        </Button>
                    </>
                }
            />

            <div data-slot="list-region" className="flex min-h-0 flex-1 flex-col overflow-hidden">
                <LogViewer
                    key={deployment.id}
                    logs={logs}
                    live={!done}
                    emptyText={done ? 'No output captured.' : 'Waiting for queue worker to start SSH deployment...'}
                    className="flex-1"
                />
            </div>
        </>
    );
}
