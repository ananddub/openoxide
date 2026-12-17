import { Link, router } from '@inertiajs/react';
import { Clock, ExternalLink, GitCommitHorizontal, Timer } from 'lucide-react';
import { deploymentTone, formatDuration, formatWhen, fullDate, TONE_STYLE } from '../../lib/deployment-format';
import { cn } from '../../lib/utils';
import { buttonVariants } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { useDeploymentLogs } from '../../hooks/useDeploymentFallbackPolling';
import { LogViewer } from './LogViewer';
import { ConvergenceTimeline } from './swarm/ConvergenceTimeline';
import { CancelDeploymentButton } from './CancelDeploymentButton';
import type { DeploymentItem } from './types';
import { ServiceIcon, type ServiceIconSource } from '../shared/ServiceIcon';

export function DeploymentLogsSheet({
    deployment,
    service,
    open,
    onOpenChange,
}: {
    deployment: DeploymentItem | undefined;
    service?: ServiceIconSource;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    return (
        <Sheet open={open && !!deployment} onOpenChange={onOpenChange}>
            <SheetContent side="right" className="overflow-hidden p-0 sm:data-[side=right]:max-w-[920px]">
                {deployment && <DeploymentLogs deployment={deployment} service={service} />}
            </SheetContent>
        </Sheet>
    );
}

function DeploymentLogs({ deployment, service }: { deployment: DeploymentItem; service?: ServiceIconSource }) {
    const tone = TONE_STYLE[deploymentTone(deployment.status)];
    const logs = useDeploymentLogs(deployment, tone.pulse, () => router.reload());

    return (
        <>
            <SheetHeader className="gap-2.5 pr-14">
                <div className="flex flex-wrap items-center gap-2.5">
                    <SheetTitle>Deployment #{deployment.id}</SheetTitle>
                    {(() => {
                        const pillClass = cn(
                            'inline-flex items-center gap-1.5 text-[11px] font-medium text-muted-foreground',
                        );
                        const content = (
                            <>
                                <span
                                    className={cn('size-1.5 rounded-full', tone.dot, tone.pulse && 'animate-pulse')}
                                />
                                {tone.label}
                            </>
                        );
                        return tone.pulse ? (
                            <CancelDeploymentButton key={deployment.id} id={deployment.id} className={pillClass}>
                                {content}
                            </CancelDeploymentButton>
                        ) : (
                            <span className={pillClass}>{content}</span>
                        );
                    })()}
                </div>
                <SheetDescription className="flex flex-wrap items-center gap-x-4 gap-y-1">
                    {service && (
                        <span className="flex items-center gap-1.5 font-medium text-foreground">
                            <ServiceIcon service={service} className="size-4" />
                            {service.name}
                        </span>
                    )}
                    <span className="flex items-center gap-1.5 font-mono" title="Commit">
                        <GitCommitHorizontal className="size-3.5" />
                        {deployment.commit_sha ? deployment.commit_sha.slice(0, 7) : '—'}
                    </span>
                    <span className="flex items-center gap-1.5" title="Duration">
                        <Timer className="size-3.5" />
                        {formatDuration(deployment.started_at, deployment.finished_at)}
                    </span>
                    <span className="flex items-center gap-1.5" title={fullDate(deployment.created_at)}>
                        <Clock className="size-3.5" />
                        {formatWhen(deployment.created_at)}
                    </span>
                </SheetDescription>
            </SheetHeader>

            <ConvergenceTimeline logs={logs} />
            <LogViewer
                key={deployment.id}
                logs={logs}
                live={tone.pulse}
                emptyText={tone.pulse ? 'Waiting for deployment output...' : 'No logs recorded for this deployment.'}
                className="flex-1"
                actions={
                    <>
                        <Link
                            href={`/deployments/${deployment.id}`}
                            aria-label="Open full page"
                            title="Open full page"
                            className={buttonVariants({ variant: 'ghost', size: 'icon-sm' })}
                        >
                            <ExternalLink className="size-3.5" />
                        </Link>
                    </>
                }
            />
        </>
    );
}
