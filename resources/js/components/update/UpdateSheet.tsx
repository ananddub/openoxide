import { CircleAlert, CircleCheck, CircleDashed, Loader2 } from 'lucide-react';
import { useState } from 'react';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import type { AppVersion } from './SidebarVersion';
import { isActive, type SystemUpdate, type UpdatePhase, type UpdateRun } from './useSystemUpdate';

const PHASES: Record<UpdatePhase, string> = {
    queued: 'Starting the updater',
    verifying: 'Verifying the release',
    stopping: 'Stopping the panel',
    backing_up: 'Backing up the database',
    activating: 'Installing the release',
    migrating: 'Migrating the database',
    starting: 'Checking the new panel',
    agents: 'Updating agents',
    rolling_back: 'Rolling back',
    completed: 'Updated',
    rolled_back: 'Rolled back',
    failed: 'Update failed',
};

const AGENT_STATES = {
    pending: 'Waiting',
    updating: 'Updating',
    updated: 'Updated',
    current: 'Already current',
    skipped: 'Skipped',
    failed: 'Failed',
} as const;

function PhaseIcon({ phase }: { phase: UpdatePhase }) {
    if (phase === 'completed') return <CircleCheck className="size-4 text-emerald-600 dark:text-emerald-400" />;
    if (phase === 'failed' || phase === 'rolled_back') {
        return <CircleAlert className="size-4 text-amber-600 dark:text-amber-400" />;
    }
    return <Loader2 className="size-4 animate-spin text-muted-foreground" />;
}

function RunProgress({ run }: { run: UpdateRun }) {
    return (
        <section aria-label="Update progress" className="space-y-3 rounded-xl border bg-card p-4">
            <div className="flex items-center gap-2">
                <PhaseIcon phase={run.phase} />
                <p className="text-sm font-medium" role="status">
                    {PHASES[run.phase]}
                </p>
                <span className="ml-auto text-xs text-muted-foreground tabular-nums">
                    {run.from_version} → {run.to_version}
                </span>
            </div>
            {run.error && <p className="text-xs text-amber-700 dark:text-amber-400">{run.error}</p>}
            <ol className="space-y-1.5 text-xs text-muted-foreground">
                {run.log.map((entry, index) => (
                    <li key={`${entry.at}-${index}`} className="flex gap-2">
                        <time className="shrink-0 tabular-nums">{new Date(entry.at * 1000).toLocaleTimeString()}</time>
                        <span className="min-w-0 break-words">{entry.message}</span>
                    </li>
                ))}
            </ol>
            {run.agents.length > 0 && (
                <ul className="divide-y divide-border border-t pt-1">
                    {run.agents.map((agent) => (
                        <li key={agent.server_id} className="py-2 text-xs">
                            <div className="flex items-center gap-2">
                                {agent.state === 'updating' ? (
                                    <Loader2 className="size-3.5 animate-spin" />
                                ) : agent.state === 'failed' ? (
                                    <CircleAlert className="size-3.5 text-amber-600 dark:text-amber-400" />
                                ) : agent.state === 'updated' || agent.state === 'current' ? (
                                    <CircleCheck className="size-3.5 text-emerald-600 dark:text-emerald-400" />
                                ) : (
                                    <CircleDashed className="size-3.5 text-muted-foreground" />
                                )}
                                <span className="min-w-0 flex-1 truncate font-medium text-foreground">
                                    {agent.name}
                                </span>
                                <span className="shrink-0 text-muted-foreground">{AGENT_STATES[agent.state]}</span>
                            </div>
                            {agent.detail && <p className="mt-0.5 pl-5.5 text-muted-foreground">{agent.detail}</p>}
                        </li>
                    ))}
                </ul>
            )}
        </section>
    );
}

function Changelog({ version, notes }: { version: string | null; notes: string | null }) {
    return (
        <section aria-label="Changelog" className="min-w-0 pt-3 [overflow-wrap:anywhere]">
            <h3 className="flex flex-wrap items-center gap-2 py-2 text-sm font-semibold">
                What's new
                {version && (
                    <span className="min-w-0 rounded-md bg-emerald-500/10 px-1.5 py-0.5 font-mono text-[11px] font-medium text-emerald-700 dark:text-emerald-400">
                        {version}
                    </span>
                )}
            </h3>
            <p className="mt-2 text-[13px] leading-relaxed whitespace-pre-wrap text-muted-foreground">
                {notes?.trim() ? notes : 'This release has no notes.'}
            </p>
        </section>
    );
}

export function UpdateSheet({ version, update }: { version: AppVersion; update: SystemUpdate }) {
    const { state, connection, busy, error, open, setOpen } = update;
    const [confirming, setConfirming] = useState(false);
    const current = state?.current ?? version.current;
    const run = state?.run;
    const running = isActive(run);
    // The page's assets belong to the release it was loaded from.
    const stale = !!state && state.current !== version.current && !running;

    return (
        <Sheet
            open={open}
            onOpenChange={(next) => {
                setOpen(next);
                setConfirming(false);
            }}
        >
            <SheetContent
                side="right"
                className="data-[side=right]:max-w-[min(460px,calc(100%-1.5rem))] sm:data-[side=right]:max-w-[460px]"
            >
                <SheetHeader className="shrink-0 py-4 pr-14 pl-5">
                    <SheetTitle className="text-base">Updates</SheetTitle>
                    <SheetDescription>
                        Running <span className="tabular-nums">{current}</span>
                        {state?.update_available && ` · ${state.latest} is available`}
                    </SheetDescription>
                </SheetHeader>

                <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-5 pb-5">
                    {connection === 'reconnecting' && (
                        <p role="alert" className="flex items-center gap-2 text-xs text-muted-foreground">
                            <Loader2 className="size-3.5 animate-spin" />
                            {running ? 'The panel is restarting. Reconnecting…' : 'Reconnecting to the panel…'}
                        </p>
                    )}
                    {connection === 'signed_out' && (
                        <p role="alert" className="text-xs text-amber-700 dark:text-amber-400">
                            Your session ended. Reload the page and sign in to see the progress.
                        </p>
                    )}
                    {run && <RunProgress run={run} />}
                    {state?.update_available && !running && <Changelog version={state.latest} notes={state.notes} />}
                    {state && !state.update_available && !running && !state.check_error && (
                        <p className="text-[13px] text-muted-foreground">
                            {state.checked_at
                                ? 'You are on the latest stable release.'
                                : 'No release check has run yet.'}
                        </p>
                    )}
                    {state?.blocked_reason && (
                        <p className="text-xs text-amber-700 dark:text-amber-400">{state.blocked_reason}</p>
                    )}
                    {state?.check_error && (
                        <p className="text-xs text-amber-700 dark:text-amber-400">{state.check_error}</p>
                    )}
                    {error && (
                        <p role="alert" className="text-xs text-destructive">
                            {error}
                        </p>
                    )}
                    {confirming && state?.can_update && !running && (
                        <p className="rounded-lg border bg-card p-3 text-xs text-muted-foreground">
                            The panel will be unavailable for a few minutes while the database is backed up and the new
                            release starts. Connected agents are updated afterwards. Deployed apps keep running.
                        </p>
                    )}
                </div>

                <SheetFooter className="shrink-0 flex-row flex-wrap justify-end gap-2 border-t px-5 py-3">
                    {stale ? (
                        <Button size="sm" onClick={update.reload}>
                            Reload to finish
                        </Button>
                    ) : (
                        <>
                            <Button
                                size="sm"
                                variant="outline"
                                className="mr-auto"
                                disabled={busy || running || connection !== 'ok'}
                                onClick={() => void update.check()}
                            >
                                Check for updates
                            </Button>
                            {state?.can_update && state.latest && !running && (
                                <Button
                                    size="sm"
                                    className="max-w-full"
                                    disabled={busy || connection !== 'ok'}
                                    onClick={() => {
                                        if (!confirming) return setConfirming(true);
                                        setConfirming(false);
                                        void update.start(state.latest as string);
                                    }}
                                >
                                    <span className="truncate">
                                        {confirming ? `Confirm update to ${state.latest}` : 'Update Now'}
                                    </span>
                                </Button>
                            )}
                        </>
                    )}
                </SheetFooter>
            </SheetContent>
        </Sheet>
    );
}
