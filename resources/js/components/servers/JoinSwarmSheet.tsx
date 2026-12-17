import { useHttp } from '@inertiajs/react';
import { Loader2, Server as ServerIcon, XCircle } from 'lucide-react';
import { useEffect, useState } from 'react';
import { errorMessage } from '../../lib/errorMessage';
import { toast } from '../../lib/toast';
import { Button } from '../ui/button';
import { Field } from '../shared/FormKit';
import { dotOption } from '../shared/OptionIcons';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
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
        http.setData({
            manager_server_id: managers[0]?.id ?? null,
            role: 'worker',
        });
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
            <SheetContent side="right">
                <SheetHeader>
                    <SheetTitle className="pr-8">Join a Swarm</SheetTitle>
                    <SheetDescription>
                        {serverName} joins the cluster of another server. The manager must be reachable on 2377/tcp,
                        7946/tcp+udp and 4789/udp.
                    </SheetDescription>
                </SheetHeader>
                <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                    {managers.length === 0 ? (
                        <p className="rounded-lg border border-border bg-secondary/40 p-4 text-xs text-muted-foreground">
                            None of your other servers is a Swarm manager yet. Initialize a Swarm on one first.
                        </p>
                    ) : (
                        <>
                            <Field label="Manager server">
                                <SearchSelect
                                    aria-label="Manager server"
                                    placeholder="Choose a manager"
                                    value={String(http.data.manager_server_id ?? '')}
                                    options={managers.map((manager) => ({
                                        value: String(manager.id),
                                        label: manager.name,
                                        detail: manager.host,
                                        icon: <ServerIcon className="text-muted-foreground" />,
                                    }))}
                                    onValueChange={(value) => http.setData('manager_server_id', Number(value))}
                                />
                            </Field>
                            <Field label="Role" hint="Managers also take part in cluster decisions.">
                                <SearchSelect
                                    aria-label="Role"
                                    value={http.data.role}
                                    options={[
                                        dotOption('worker', 'Worker', 'muted'),
                                        dotOption('manager', 'Manager', 'info'),
                                    ]}
                                    onValueChange={(value) => http.setData('role', value as 'worker' | 'manager')}
                                />
                            </Field>
                        </>
                    )}
                    {error && (
                        <div className="flex items-start gap-2 rounded-lg border border-danger-border bg-danger-bg px-3 py-2.5 text-xs text-danger">
                            <XCircle className="mt-0.5 size-3.5 shrink-0" />
                            <span className="break-words">{error}</span>
                        </div>
                    )}
                </div>
                <SheetFooter>
                    <Button
                        type="button"
                        className="h-10 px-5"
                        disabled={http.processing || http.data.manager_server_id === null}
                        onClick={join}
                    >
                        {http.processing && <Loader2 className="size-3.5 animate-spin" />}
                        Join Swarm
                    </Button>
                </SheetFooter>
            </SheetContent>
        </Sheet>
    );
}
