import { router } from '@inertiajs/react';
import {
    Ban,
    GitBranch,
    Hammer,
    KeyRound,
    Loader2,
    MoreVertical,
    Pencil,
    Play,
    RefreshCw,
    Rocket,
    Terminal,
} from 'lucide-react';
import { useState } from 'react';
import { Button } from '../ui/button';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../ui/dropdown';
import { CancelDeploymentButton } from './CancelDeploymentButton';
import { buildsFromCode } from './ServiceConfigSheets';
import type { ServiceDetail } from './types';

interface HeaderActionsProps {
    service: ServiceDetail;
    isDeploying: boolean;
    activeDeploymentId?: number | null;
    onDeploy: () => void;
    onOpenTerminal: () => void;
    onOpenEnv: () => void;
    onOpenSource?: () => void;
    onOpenBuild?: () => void;
    onOpenCredentials?: () => void;
}

export function HeaderActions({
    service,
    isDeploying,
    activeDeploymentId,
    onDeploy,
    onOpenTerminal,
    onOpenEnv,
    onOpenSource,
    onOpenBuild,
    onOpenCredentials,
}: HeaderActionsProps) {
    const [busy, setBusy] = useState<string | null>(null);
    const st = (service.status || '').toUpperCase();
    const isBusyStatus = [
        'DEPLOYING',
        'QUEUED',
        'PENDING',
        'PREPARING',
        'STOPPING',
        'CANCELLING',
        'PROVISIONING',
    ].includes(st);
    const isRunning = ['RUNNING', 'ACTIVE', 'HEALTHY', 'DEPLOYED', 'READY'].includes(st);
    const disabled = busy !== null || isBusyStatus || isDeploying;

    const trigger = (action: 'restart' | 'stop') => {
        setBusy(action);
        router.post(
            `/services/${service.id}/${action}`,
            {},
            {
                preserveScroll: true,
                onFinish: () => setBusy(null),
            },
        );
    };

    const item = 'cursor-pointer gap-2';
    const editSource = service.kind !== 'database' ? onOpenSource : undefined;
    const editBuild = service.kind === 'app' && !buildsFromCode(service) ? onOpenBuild : undefined;
    const editCredentials = service.kind === 'database' ? onOpenCredentials : undefined;

    return (
        <div className="flex shrink-0 items-center gap-2">
            {isDeploying && activeDeploymentId ? (
                <CancelDeploymentButton
                    key={activeDeploymentId}
                    id={activeDeploymentId}
                    className="size-8 text-muted-foreground [&>span:last-child]:gap-0 [&>span:last-child]:text-[0px]"
                >
                    <Loader2 className="size-4 animate-spin" />
                </CancelDeploymentButton>
            ) : (
                <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    title="Deploy"
                    aria-label="Deploy"
                    disabled={disabled}
                    onClick={onDeploy}
                    aria-busy={isDeploying}
                    className="size-8 text-muted-foreground hover:text-foreground"
                >
                    {isDeploying ? <Loader2 className="size-4 animate-spin" /> : <Rocket className="size-4" />}
                </Button>
            )}

            <DropdownMenu>
                <DropdownMenuTrigger
                    render={
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            title="More actions"
                            aria-label="More actions"
                            className="size-8 text-muted-foreground hover:text-foreground"
                        />
                    }
                >
                    <MoreVertical className="size-4" />
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end" className="w-56">
                    {editSource && (
                        <DropdownMenuItem className={item} onClick={editSource}>
                            {service.kind === 'app' ? (
                                <GitBranch className="size-3.5" />
                            ) : (
                                <Pencil className="size-3.5" />
                            )}
                            {service.kind === 'app' ? 'Source & Provider' : 'Edit source'}
                        </DropdownMenuItem>
                    )}
                    {editBuild && (
                        <DropdownMenuItem className={item} onClick={editBuild}>
                            <Hammer className="size-3.5" />
                            Build settings
                        </DropdownMenuItem>
                    )}
                    {editCredentials && (
                        <DropdownMenuItem className={item} onClick={editCredentials}>
                            <Pencil className="size-3.5" />
                            Edit credentials
                        </DropdownMenuItem>
                    )}
                    {(editSource || editBuild || editCredentials) && <DropdownMenuSeparator />}
                    {isRunning ? (
                        <DropdownMenuItem
                            className={`${item} text-red-600 dark:text-red-400`}
                            disabled={busy !== null || isDeploying}
                            onClick={() => trigger('stop')}
                        >
                            <Ban className="size-3.5" />
                            Stop
                        </DropdownMenuItem>
                    ) : (
                        <DropdownMenuItem className={item} disabled={disabled} onClick={onDeploy}>
                            <Play className="size-3.5" />
                            Start
                        </DropdownMenuItem>
                    )}
                    {service.kind !== 'database' && (
                        <DropdownMenuItem className={item} disabled={disabled} onClick={() => trigger('restart')}>
                            <RefreshCw className="size-3.5" />
                            Restart
                        </DropdownMenuItem>
                    )}
                    <DropdownMenuItem className={item} disabled={disabled || !isRunning} onClick={onOpenTerminal}>
                        <Terminal className="size-3.5" />
                        Open terminal
                    </DropdownMenuItem>
                    <DropdownMenuSeparator />
                    <DropdownMenuItem className={item} onClick={onOpenEnv}>
                        <KeyRound className="size-3.5" />
                        Environment variables
                    </DropdownMenuItem>
                </DropdownMenuContent>
            </DropdownMenu>
        </div>
    );
}
