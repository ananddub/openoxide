import { usePage } from '@inertiajs/react';
import { useEcho } from '@laravel/echo-react';
import type { SwarmSnapshotEvent } from '../components/servers/swarmTypes';

export type SwarmAction = 'init' | 'join' | 'move' | 'leave' | 'promote' | 'demote' | 'update' | 'remove';
export type SwarmPhase = 'queued' | 'started' | 'completed' | 'failed';

/** A `swarm.operation` broadcast, and the body of the `202` that queued the operation. */
export interface SwarmOperationEvent {
    /** The workspace of the server; `null` for rows no workspace has claimed. */
    workspace_id?: number | null;
    operation_id: string;
    action: SwarmAction;
    phase: SwarmPhase;
    server_id: number;
    node_id?: string | null;
    cluster_id?: string | null;
    message?: string | null;
    code?: string | null;
    warnings?: string[];
}

export const ACTION_LABEL: Record<SwarmAction, string> = {
    init: 'Initializing…',
    join: 'Joining…',
    move: 'Moving…',
    leave: 'Leaving…',
    promote: 'Promoting…',
    demote: 'Demoting…',
    update: 'Updating…',
    remove: 'Removing…',
};

/** Pushes every Swarm operation and fresh cluster snapshot of the signed-in user; render it only when Echo is configured. */
export function SwarmRealtime({
    userId,
    onEvent,
    onSnapshot,
}: {
    userId: number;
    onEvent: (event: SwarmOperationEvent) => void;
    onSnapshot: (event: SwarmSnapshotEvent) => void;
}) {
    const active = usePage<{
        auth?: { workspaces?: { active: { id: number } } };
    }>().props.auth?.workspaces?.active.id;
    // The channel carries every workspace of the user; this page shows only the active one.
    const inWorkspace = (workspaceId?: number | null) =>
        workspaceId == null || active === undefined || workspaceId === active;
    useEcho<SwarmOperationEvent>(`user.${userId}`, '.swarm.operation', (event) => {
        if (inWorkspace(event.workspace_id)) onEvent(event);
    });
    useEcho<SwarmSnapshotEvent>(`user.${userId}`, '.swarm.snapshot', (event) => {
        if (inWorkspace(event.workspace_id)) onSnapshot(event);
    });
    return null;
}
