import { router, useHttp } from '@inertiajs/react';
import { Loader2, XCircle } from 'lucide-react';
import { useEffect, useState } from 'react';
import { OsLogo } from '../OsLogo';
import { errorMessage } from '../../lib/errorMessage';
import { toast } from '../../lib/toast';
import { Button } from '../ui/button';
import { Field } from '../shared/FormKit';
import { dotOption } from '../shared/OptionIcons';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import type { SwarmManagerServer } from './swarmTypes';

function serverOption(server: SwarmManagerServer) {
    return {
        value: String(server.id),
        label: server.name,
        detail: server.host,
        icon: (
            <span className="inline-flex shrink-0 *:size-4 *:border-0 *:bg-transparent [&_img]:size-4 [&_svg]:size-4">
                <OsLogo osInfo={server.os_info} />
            </span>
        ),
    };
}

interface JoinResponse {
    warnings?: string[];
}

/** Joins a standalone server to a Swarm that another of the user's servers manages. */
export function JoinSwarmSheet({
    serverId,
    serverName,
    candidates,
    managers,
    initialManagerId,
    initialRole = 'worker',
    open,
    onClose,
    onJoined,
}: {
    /** Fixed server to add; leave unset together with `candidates` to let the user pick one. */
    serverId?: number;
    serverName?: string;
    candidates?: SwarmManagerServer[];
    managers: SwarmManagerServer[];
    initialManagerId?: number;
    initialRole?: 'worker' | 'manager';
    open: boolean;
    onClose: () => void;
    onJoined: () => void;
}) {
    const http = useHttp<{ manager_server_id: number | null; role: 'worker' | 'manager' }, JoinResponse>({
        manager_server_id: null,
        role: 'worker',
    });
    const [error, setError] = useState<string | null>(null);
    const [picked, setPicked] = useState<number | null>(null);
    const targetId = serverId ?? picked;
    const targetName = serverName ?? candidates?.find((item) => item.id === targetId)?.name ?? 'Server';
    const choices = managers.filter((manager) => manager.id !== targetId);

    useEffect(() => {
        if (!open) return;
        setError(null);
        const firstTarget = serverId ?? candidates?.[0]?.id ?? null;
        setPicked(firstTarget);
        http.setData({
            manager_server_id: initialManagerId ?? managers.find((manager) => manager.id !== firstTarget)?.id ?? null,
            role: initialRole,
        });
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open]);

    const join = () => {
        if (targetId === null) return;
        setError(null);
        http.post(`/servers/${targetId}/swarm/joins`, {
            onSuccess: (response: unknown) => {
                const warnings = (response as JoinResponse).warnings ?? [];
                toast.success([`${targetName} joined the Swarm.`, ...warnings].join(' '));
                onJoined();
                router.reload({ only: ['servers', 'clusters'] });
                onClose();
            },
            onHttpException: (response) => setError(errorMessage(response.data) ?? 'Could not join the Swarm.'),
        }).catch(() => undefined);
    };

    return (
        <Sheet open={open} onOpenChange={(next) => !next && onClose()}>
            <SheetContent side="right">
                <SheetHeader>
                    <SheetTitle className="pr-8">Add server to cluster</SheetTitle>
                    <SheetDescription>
                        {serverId === undefined
                            ? 'Pick a server and the cluster it should join.'
                            : `${targetName} joins another server's cluster.`}{' '}
                        If it already runs an empty Swarm, that is replaced automatically.
                    </SheetDescription>
                </SheetHeader>
                <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                    {choices.length === 0 ? (
                        <p className="rounded-lg border border-border bg-secondary/40 p-4 text-xs text-muted-foreground">
                            No cluster to join yet. Click Init Swarm on one of your servers first, then add the others.
                        </p>
                    ) : (
                        <>
                            {serverId === undefined && (
                                <Field label="Server to add">
                                    <SearchSelect
                                        aria-label="Server to add"
                                        placeholder="Choose a server"
                                        searchable
                                        searchPlaceholder="Search servers..."
                                        value={String(targetId ?? '')}
                                        options={(candidates ?? []).map(serverOption)}
                                        onValueChange={(value) => {
                                            const next = Number(value);
                                            setPicked(next);
                                            if (http.data.manager_server_id === next)
                                                http.setData(
                                                    'manager_server_id',
                                                    managers.find((manager) => manager.id !== next)?.id ?? null,
                                                );
                                        }}
                                    />
                                </Field>
                            )}
                            <Field label="Join cluster of">
                                <SearchSelect
                                    aria-label="Manager server"
                                    placeholder="Choose a manager"
                                    searchable
                                    searchPlaceholder="Search managers..."
                                    disabled={initialManagerId !== undefined}
                                    value={String(http.data.manager_server_id ?? '')}
                                    options={choices.map(serverOption)}
                                    onValueChange={(value) => http.setData('manager_server_id', Number(value))}
                                />
                            </Field>
                            <Field
                                label="Role"
                                hint="Worker runs apps. Manager also runs the cluster; most servers should be workers."
                            >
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
                        disabled={http.processing || http.data.manager_server_id === null || targetId === null}
                        onClick={join}
                    >
                        {http.processing && <Loader2 className="size-3.5 animate-spin" />}
                        Add server
                    </Button>
                </SheetFooter>
            </SheetContent>
        </Sheet>
    );
}
