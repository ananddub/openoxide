import { router } from '@inertiajs/react';
import { Ban, GitBranch, Hammer, KeyRound, Loader2, Pencil, Play, RefreshCw, Rocket, Terminal } from 'lucide-react';
import { useState } from 'react';
import { Button } from '../ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '../ui/dropdown';
import { CancelDeploymentButton } from './CancelDeploymentButton';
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

    const iconBtn = 'size-8 text-muted-foreground hover:text-foreground';

    return (
        <div className="flex shrink-0 items-center gap-1">
            {isDeploying && activeDeploymentId ? (
                <CancelDeploymentButton
                    key={activeDeploymentId}
                    id={activeDeploymentId}
                    className="h-8 px-2.5 text-sm font-medium text-muted-foreground"
                >
                    <Loader2 className="size-4 animate-spin" />
                    Deploying...
                </CancelDeploymentButton>
            ) : (
                <Button
                    type="button"
                    variant="ghost"
                    size={isDeploying ? 'sm' : 'icon'}
                    title={isDeploying ? 'Deploying...' : 'Deploy'}
                    disabled={disabled}
                    onClick={onDeploy}
                    aria-label={isDeploying ? 'Deploying...' : 'Deploy'}
                    aria-busy={isDeploying}
                    className={isDeploying ? 'h-8 text-muted-foreground' : iconBtn}
                >
                    {isDeploying ? (
                        <>
                            <Loader2 className="size-4 animate-spin" />
                            Deploying...
                        </>
                    ) : (
                        <Rocket className="size-4" />
                    )}
                </Button>
            )}

            {service.kind !== 'database' && (
                <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    title="Restart"
                    aria-label="Restart"
                    disabled={disabled}
                    onClick={() => trigger('restart')}
                    className={iconBtn}
                >
                    <RefreshCw className={busy === 'restart' ? 'size-4 animate-spin' : 'size-4'} />
                </Button>
            )}

            {isRunning ? (
                <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    title="Stop"
                    aria-label="Stop"
                    disabled={busy !== null || isDeploying}
                    onClick={() => trigger('stop')}
                    className="size-8 text-red-600 transition-colors hover:bg-red-500/10 hover:text-red-700 dark:text-red-400 dark:hover:bg-red-400/15 dark:hover:text-red-300"
                >
                    {busy === 'stop' ? <RefreshCw className="size-4 animate-spin" /> : <Ban className="size-4" />}
                </Button>
            ) : (
                <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    title="Start"
                    aria-label="Start"
                    disabled={disabled}
                    onClick={onDeploy}
                    className={iconBtn}
                >
                    <Play className="size-4" />
                </Button>
            )}

            <Button
                type="button"
                variant="ghost"
                size="icon"
                title="Terminal"
                aria-label="Terminal"
                disabled={disabled || !isRunning}
                onClick={onOpenTerminal}
                className={iconBtn}
            >
                <Terminal className="size-4" />
            </Button>

            <Button
                type="button"
                variant="ghost"
                size="icon"
                title="Environment variables"
                aria-label="Environment variables"
                onClick={onOpenEnv}
                className={iconBtn}
            >
                <KeyRound className="size-4" />
            </Button>

            {service.kind === 'app' && (onOpenSource || onOpenBuild) && (
                <DropdownMenu>
                    <DropdownMenuTrigger
                        render={
                            <Button
                                type="button"
                                variant="ghost"
                                size="icon"
                                title="Edit configuration"
                                aria-label="Edit configuration"
                                className={iconBtn}
                            />
                        }
                    >
                        <Pencil className="size-4" />
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="w-52">
                        {onOpenSource && (
                            <DropdownMenuItem className="cursor-pointer gap-2" onClick={onOpenSource}>
                                <GitBranch className="size-3.5" />
                                Source & Provider
                            </DropdownMenuItem>
                        )}
                        {onOpenBuild && (
                            <DropdownMenuItem className="cursor-pointer gap-2" onClick={onOpenBuild}>
                                <Hammer className="size-3.5" />
                                Build
                            </DropdownMenuItem>
                        )}
                    </DropdownMenuContent>
                </DropdownMenu>
            )}

            {service.kind === 'compose' && onOpenSource && (
                <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    title="Edit source"
                    aria-label="Edit source"
                    onClick={onOpenSource}
                    className={iconBtn}
                >
                    <Pencil className="size-4" />
                </Button>
            )}

            {service.kind === 'database' && onOpenCredentials && (
                <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    title="Edit credentials"
                    aria-label="Edit credentials"
                    onClick={onOpenCredentials}
                    className={iconBtn}
                >
                    <Pencil className="size-4" />
                </Button>
            )}
        </div>
    );
}
