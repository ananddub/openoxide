import { usePage, usePoll } from '@inertiajs/react';
import { echo, echoIsConfigured } from '@laravel/echo-react';
import { useContext, useEffect, useEffectEvent, useRef, useState } from 'react';
import { DashboardRealtimeConnected } from './useDashboardRealtime';

const EVENT = '.deployment.log';
const POLL_MS = 500;
// With live updates on, polling is only the safety net for a broadcast that never arrives.
const SAFETY_POLL_MS = 1500;
const encoder = new TextEncoder();
const byteLength = (text: string) => encoder.encode(text).length;

interface LogDelta {
    text: string;
    offset: number;
    done: boolean;
}

/** Polls the given props while `active` and live dashboard updates are off; returns whether they are on. */
export function useDeploymentFallbackPolling(active: boolean, only: string[]) {
    const connected = useContext(DashboardRealtimeConnected);
    const { start, stop } = usePoll(2000, { only }, { autoStart: false });

    useEffect(() => {
        if (active && !connected) start();
        return stop;
    }, [active, connected, start, stop]);

    return connected;
}

/**
 * A deployment's log text kept current while it runs. New text arrives as `deployment.log`
 * broadcasts, or as offset-based deltas fetched every 500 ms when live updates are off, so the
 * full deployment is never reloaded just to grow the log. The delta fetch keeps running (slower)
 * while live updates are on, so a lost broadcast delays the log by seconds, not until the end.
 */
export function useDeploymentLogs(
    deployment: { id: number; logs?: string | null },
    active: boolean,
    onFinished?: () => void,
) {
    const connected = useContext(DashboardRealtimeConnected);
    const userId = usePage<{ auth?: { user?: { id: number } } }>().props.auth?.user?.id;
    const [text, setText] = useState(deployment.logs ?? '');
    const bytes = useRef(byteLength(text));
    const fetching = useRef(false);
    const id = deployment.id;

    // The server copy wins once it is at least as far along (also after the final heading rewrite).
    const shownId = useRef(id);
    useEffect(() => {
        const server = deployment.logs ?? '';
        const size = byteLength(server);
        const switched = shownId.current !== id;
        shownId.current = id;
        if (switched || !active || size >= bytes.current) {
            bytes.current = size;
            setText(server);
        }
    }, [id, deployment.logs, active]);

    const append = (chunk: string) => {
        if (!chunk) return;
        bytes.current += byteLength(chunk);
        setText((current) => current + chunk);
    };

    const fetchDelta = useEffectEvent(async (resync = false) => {
        if (fetching.current) return;
        fetching.current = true;
        try {
            const from = resync ? 0 : bytes.current;
            const response = await fetch(`/deployments/${id}/logs?from=${from}`, {
                headers: { Accept: 'application/json', 'X-Requested-With': 'XMLHttpRequest' },
                credentials: 'same-origin',
            });
            if (!response.ok) return;
            const delta = (await response.json()) as LogDelta;
            if (resync) {
                bytes.current = delta.offset;
                setText(delta.text);
            } else if (delta.offset - byteLength(delta.text) === bytes.current) {
                append(delta.text);
            } else if (delta.text !== '' || delta.offset !== bytes.current) {
                // The server text was rewritten (or ours drifted): start over from its copy.
                fetching.current = false;
                await fetchDelta(true);
            }
            if (delta.done) onFinished?.();
        } catch {
            // The next tick tries again.
        } finally {
            fetching.current = false;
        }
    });

    const onEvent = useEffectEvent((event: { deployment_id: number; offset: number; text: string }) => {
        if (event.deployment_id !== id) return;
        if (event.offset === bytes.current) append(event.text);
        else if (event.offset > bytes.current) void fetchDelta();
    });

    useEffect(() => {
        if (!active || userId == null || !echoIsConfigured()) return;
        const channel = echo<'reverb'>().private(`user.${userId}`);
        const listener = (event: { deployment_id: number; offset: number; text: string }) => onEvent(event);
        channel.listen(EVENT, listener);
        return () => {
            channel.stopListening(EVENT, listener);
        };
    }, [active, userId]);

    useEffect(() => {
        if (!active) return;
        void fetchDelta();
        const timer = setInterval(() => void fetchDelta(), connected ? SAFETY_POLL_MS : POLL_MS);
        return () => clearInterval(timer);
    }, [active, connected, id]);

    // Missed broadcasts (a dropped link) are caught up when the connection returns.
    useEffect(() => {
        if (active && connected) void fetchDelta();
    }, [active, connected]);

    return text;
}
