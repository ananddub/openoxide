import { Monitor } from 'lucide-react';
import { useEffect, useState } from 'react';
import { csrfToken } from '../../lib/csrfToken';
import { Button } from '../ui/button';

interface ActiveSession {
    key: string;
    ip_address: string | null;
    browser: string;
    os: string;
    last_activity: string;
    is_current: boolean;
}

const endpoint = '/settings/sessions';

export function ActiveSessions() {
    const [sessions, setSessions] = useState<ActiveSession[] | null>();
    const [error, setError] = useState('');
    const [pending, setPending] = useState(false);
    const [revision, setRevision] = useState(0);
    const refresh = () => setRevision((value) => value + 1);

    useEffect(() => {
        const controller = new AbortController();

        async function load() {
            try {
                const response = await fetch(endpoint, {
                    headers: { Accept: 'application/json' },
                    cache: 'no-store',
                    signal: controller.signal,
                });
                if (!response.ok) throw new Error();
                const data: ActiveSession[] | null = await response.json();
                if (!controller.signal.aborted) setSessions(data);
            } catch {
                if (!controller.signal.aborted) setError('Could not load active sessions.');
            }
        }

        void load();
        return () => controller.abort();
    }, [revision]);

    useEffect(() => {
        const invalidate = () => setRevision((value) => value + 1);
        window.addEventListener('dashboard:settings-invalidated', invalidate);
        window.addEventListener('focus', invalidate);
        return () => {
            window.removeEventListener('dashboard:settings-invalidated', invalidate);
            window.removeEventListener('focus', invalidate);
        };
    }, []);

    async function revoke(key?: string) {
        setPending(true);
        setError('');

        try {
            const response = await fetch(key ? `${endpoint}/${encodeURIComponent(key)}` : endpoint, {
                method: 'DELETE',
                headers: {
                    Accept: 'application/json',
                    'X-XSRF-TOKEN': csrfToken(),
                },
            });
            if (!response.ok && !(key && response.status === 404)) throw new Error();
            refresh();
        } catch {
            setError('Could not sign out the selected devices.');
        } finally {
            setPending(false);
        }
    }

    return (
        <section className="rounded-xl border bg-card">
            <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-3.5">
                <h3 className="text-[13px] font-medium">Active sessions</h3>
                {sessions?.some((session) => !session.is_current) && (
                    <Button type="button" variant="outline" size="sm" disabled={pending} onClick={() => void revoke()}>
                        Sign out other devices
                    </Button>
                )}
            </div>
            {error && (
                <p role="alert" className="px-4 pb-3 text-xs text-destructive">
                    {error}{' '}
                    <button
                        type="button"
                        className="cursor-pointer underline"
                        onClick={() => {
                            setError('');
                            refresh();
                        }}
                    >
                        Refresh
                    </button>
                </p>
            )}
            {sessions === undefined && !error && <p className="px-4 pb-3 text-xs text-muted-foreground">Loading…</p>}
            {sessions === null && (
                <p className="px-4 pb-3 text-xs text-muted-foreground">Available with database-backed sessions.</p>
            )}
            {sessions?.length === 0 && (
                <p className="px-4 pb-3 text-xs text-muted-foreground">No active sessions found.</p>
            )}
            {sessions && sessions.length > 0 && (
                <ul className="divide-y border-t">
                    {sessions.map((session) => {
                        const label = `${session.browser} on ${session.os}`;
                        return (
                            <li key={session.key} className="flex flex-wrap items-center gap-3 px-4 py-3">
                                <Monitor className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                                <div className="min-w-0 grow">
                                    <p className="flex flex-wrap items-center gap-2 text-[13px] font-medium">
                                        {label}
                                        {session.is_current && (
                                            <span className="rounded-full bg-muted px-2 py-0.5 text-[11px]">
                                                Current
                                            </span>
                                        )}
                                    </p>
                                    <p className="mt-0.5 text-xs text-muted-foreground">
                                        {session.ip_address ?? 'Unknown IP'}
                                        {' · Last active '}
                                        <time dateTime={session.last_activity}>
                                            {new Date(session.last_activity).toLocaleString()}
                                        </time>
                                    </p>
                                </div>
                                {!session.is_current && (
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="sm"
                                        disabled={pending}
                                        aria-label={`Revoke ${label} session`}
                                        onClick={() => void revoke(session.key)}
                                    >
                                        Revoke
                                    </Button>
                                )}
                            </li>
                        );
                    })}
                </ul>
            )}
        </section>
    );
}
