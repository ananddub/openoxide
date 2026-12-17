import { useHttp } from '@inertiajs/react';
import { Loader2 } from 'lucide-react';
import { useEffect, useState } from 'react';
import { errorMessage } from '../../lib/errorMessage';
import { toast } from '../../lib/toast';
import { Button } from '../ui/button';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../ui/select';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import type { SwarmManagerServer } from './swarmTypes';

interface JoinResponse {
    warnings?: string[];
}

/** Joins a standalone server to a Swarm that another of the user's servers manages. */
export function JoinSwarmSheet({
    serverId,
    serverName,
    managers,
    open,
    onClose,
    onJoined,
}: {
    serverId: number;
    serverName: string;
    managers: SwarmManagerServer[];
    open: boolean;
    onClose: () => void;
    onJoined: () => void;
}) {
    const http = useHttp<{ manager_server_id: number | null; role: 'worker' | 'manager' }, JoinResponse>({
        manager_server_id: null,
        role: 'worker',
    });
    const [error, setError] = useState<string | null>(null);

    useEffect(() => {
        if (!open) return;
        setError(null);
        http.setData({ manager_server_id: managers[0]?.id ?? null, role: 'worker' });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open]);

    const join = () => {
        setError(null);
        http.post(`/servers/${serverId}/swarm/joins`, {
            onSuccess: (response: unknown) => {
                const warnings = (response as JoinResponse).warnings ?? [];
                toast.success([`${serverName} joined the Swarm.`, ...warnings].join(' '));
                onJoined();
                onClose();
            },
            onHttpException: (response) => setError(errorMessage(response.data) ?? 'Could not join the Swarm.'),
        }).catch(() => undefined);
    };

    return (
        <Sheet open={open} onOpenChange={(next) => !next && onClose()}>
            <SheetContent side="right" className="w-full sm:data-[side=right]:max-w-[480px]">
                <SheetHeader>
                    <SheetTitle className="pr-8">Join a Swarm</SheetTitle>
                    <SheetDescription>
                        {serverName} joins the cluster of another server. The manager must be reachable on 2377/tcp,
                        7946/tcp+udp and 4789/udp.
                    </SheetDescription>
                </SheetHeader>
                <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-6 py-5">
                    {managers.length === 0 ? (
                        <p className="text-xs text-muted-foreground">
                            None of your other servers is a Swarm manager yet. Initialize a Swarm on one first.
                        </p>
                    ) : (
                        <>
                            <label className="block space-y-1.5 text-xs font-medium text-foreground">
                                Manager server
                                <Select
                                    value={http.data.manager_server_id}
                                    onValueChange={(value) => http.setData('manager_server_id', value as number)}
                                >
                                    <SelectTrigger aria-label="Manager server">
                                        <SelectValue placeholder="Choose a manager" />
                                    </SelectTrigger>
                                    <SelectContent>
                                        {managers.map((manager) => (
                                            <SelectItem key={manager.id} value={manager.id}>
                                                {manager.name} · {manager.host}
                                            </SelectItem>
                                        ))}
                                    </SelectContent>
                                </Select>
                            </label>
                            <label className="block space-y-1.5 text-xs font-medium text-foreground">
                                Role
                                <Select
                                    value={http.data.role}
                                    onValueChange={(value) => http.setData('role', value as 'worker' | 'manager')}
                                >
                                    <SelectTrigger aria-label="Role">
                                        <SelectValue />
                                    </SelectTrigger>
                                    <SelectContent>
                                        <SelectItem value="worker">Worker</SelectItem>
                                        <SelectItem value="manager">Manager</SelectItem>
                                    </SelectContent>
                                </Select>
                            </label>
                        </>
                    )}
                    {error && <p className="text-xs text-destructive">{error}</p>}
                    <div className="flex justify-end">
                        <Button
                            type="button"
                            size="sm"
                            disabled={http.processing || http.data.manager_server_id === null}
                            onClick={join}
                        >
                            {http.processing && <Loader2 className="size-3.5 animate-spin" />}
                            Join Swarm
                        </Button>
                    </div>
                </div>
            </SheetContent>
        </Sheet>
    );
}
