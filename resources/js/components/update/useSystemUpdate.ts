import { useCallback, useEffect, useState } from 'react';
import { csrfToken } from '../../lib/csrfToken';

export type UpdatePhase =
    | 'queued'
    | 'verifying'
    | 'stopping'
    | 'backing_up'
    | 'activating'
    | 'migrating'
    | 'starting'
    | 'agents'
    | 'rolling_back'
    | 'completed'
    | 'rolled_back'
    | 'failed';

export interface UpdateRun {
    id: string;
    from_version: string;
    to_version: string;
    phase: UpdatePhase;
    error?: string | null;
    created_at: number;
    log: { at: number; message: string }[];
    agents: {
        server_id: number;
        name: string;
        state: 'pending' | 'updating' | 'updated' | 'current' | 'skipped' | 'failed';
        detail?: string | null;
    }[];
}

export interface UpdateState {
    current: string;
    latest: string | null;
    update_available: boolean;
    notes: string | null;
    checked_at: number | null;
    check_error: string | null;
    can_update: boolean;
    blocked_reason: string | null;
    run: UpdateRun | null;
}

/** How the last poll went; the panel is expected to be unreachable while it restarts. */
export type Connection = 'ok' | 'reconnecting' | 'signed_out';

export const isActive = (run: UpdateRun | null | undefined) =>
    !!run && !['completed', 'rolled_back', 'failed'].includes(run.phase);

export const tagged = (version: string) => (version.startsWith('v') ? version : `v${version}`);

const POLL_MS = 2000;
const REOPEN_KEY = 'openoxide.updateSheet';

async function send(path: string, body?: unknown): Promise<Response> {
    return fetch(path, {
        method: body === undefined ? 'GET' : 'POST',
        headers: {
            Accept: 'application/json',
            ...(body === undefined ? {} : { 'Content-Type': 'application/json', 'X-XSRF-TOKEN': csrfToken() }),
        },
        body: body === undefined ? undefined : JSON.stringify(body),
        credentials: 'same-origin',
        cache: 'no-store',
        signal: AbortSignal.timeout(15000),
    });
}

async function failure(response: Response): Promise<string> {
    const body = (await response.json().catch(() => null)) as { message?: string } | null;
    return body?.message ?? `The request failed (${response.status}).`;
}

function reopenRequested() {
    try {
        return sessionStorage.getItem(REOPEN_KEY) === '1';
    } catch {
        return false;
    }
}

export function useSystemUpdate(enabled: boolean) {
    const [open, setOpen] = useState(reopenRequested);
    const [state, setState] = useState<UpdateState | null>(null);
    const [connection, setConnection] = useState<Connection>('ok');
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    const refresh = useCallback(async () => {
        try {
            const response = await send('/system/updates');
            if (response.status === 401 || response.status === 419) {
                setConnection('signed_out');
                return;
            }
            if (!response.ok) throw new Error(String(response.status));
            setState((await response.json()) as UpdateState);
            setConnection('ok');
        } catch {
            setConnection('reconnecting');
        }
    }, []);

    const active = isActive(state?.run);
    // Loaded once so a refresh mid-update picks the run up again, then polled while it moves.
    useEffect(() => {
        if (enabled) void refresh();
    }, [enabled, open, refresh]);

    useEffect(() => {
        if (!enabled || !(active || connection === 'reconnecting')) return;
        const timer = setInterval(() => void refresh(), POLL_MS);
        return () => clearInterval(timer);
    }, [enabled, active, connection, refresh]);

    useEffect(() => {
        try {
            sessionStorage.removeItem(REOPEN_KEY);
        } catch {
            // Only loses the convenience of the sheet reopening after a reload.
        }
    }, []);

    /** The new release ships new assets; the sheet comes back open after loading them. */
    const reload = () => {
        try {
            sessionStorage.setItem(REOPEN_KEY, '1');
        } catch {
            // See above.
        }
        window.location.reload();
    };

    const post = async (path: string, body: unknown) => {
        setBusy(true);
        setError(null);
        try {
            const response = await send(path, body);
            if (!response.ok) setError(await failure(response));
        } catch {
            setError('The panel did not answer.');
        }
        await refresh();
        setBusy(false);
    };

    return {
        open,
        setOpen,
        state,
        connection,
        busy,
        error,
        reload,
        check: () => post('/system/update-checks', {}),
        start: (version: string) => post('/system/updates', { version }),
    };
}

export type SystemUpdate = ReturnType<typeof useSystemUpdate>;
