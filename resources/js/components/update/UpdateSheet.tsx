import {
    ArrowRight,
    ArrowUpCircle,
    CircleAlert,
    CircleCheck,
    CircleDashed,
    Clock,
    FileText,
    type LucideIcon,
    Loader2,
    RefreshCw,
} from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import type { AppVersion } from './SidebarVersion';
import {
    isActive,
    type SystemUpdate,
    tagged,
    type UpdatePhase,
    type UpdateRun,
    type UpdateState,
} from './useSystemUpdate';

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

// The forward path of a run, in order; rollback and terminal phases have no position on it.
const STEPS: UpdatePhase[] = [
    'queued',
    'verifying',
    'stopping',
    'backing_up',
    'activating',
    'migrating',
    'starting',
    'agents',
];

const TONES = {
    neutral: 'border-border bg-muted text-muted-foreground',
    info: 'border-primary/25 bg-primary/10 text-primary',
    success: 'border-success-border bg-success-bg text-success',
    warning: 'border-warning-border bg-warning-bg text-warning',
    danger: 'border-danger-border bg-danger-bg text-danger',
};

type Tone = keyof typeof TONES;

function IconTile({ icon: Icon, tone, spin }: { icon: LucideIcon; tone: Tone; spin?: boolean }) {
    return (
        <span
            aria-hidden="true"
            className={`flex size-9 shrink-0 items-center justify-center rounded-lg border ${TONES[tone]}`}
        >
            <Icon className={`size-4.5 ${spin ? 'animate-spin' : ''}`} strokeWidth={1.8} />
        </span>
    );
}

function Notice({
    tone,
    icon: Icon = CircleAlert,
    spin,
    role,
    children,
}: {
    tone: Tone;
    icon?: LucideIcon;
    spin?: boolean;
    role?: 'alert';
    children: ReactNode;
}) {
    return (
        <div role={role} className={`flex shrink-0 gap-2.5 rounded-lg border px-3 py-2.5 ${TONES[tone]}`}>
            <Icon aria-hidden="true" className={`mt-0.5 size-3.5 shrink-0 ${spin ? 'animate-spin' : ''}`} />
            <p className="min-w-0 text-xs leading-relaxed [overflow-wrap:anywhere]">{children}</p>
        </div>
    );
}

function VersionTile({ label, version, highlight }: { label: string; version: string; highlight?: boolean }) {
    return (
        <div
            className={`min-w-0 rounded-lg border px-3 py-2.5 ${highlight ? 'border-primary/25 bg-primary/10' : 'bg-background'}`}
        >
            <p className={`text-[11px] font-medium ${highlight ? 'text-primary' : 'text-muted-foreground'}`}>{label}</p>
            <p className="mt-0.5 truncate font-mono text-sm font-semibold text-foreground tabular-nums" title={version}>
                {tagged(version)}
            </p>
        </div>
    );
}

interface Status {
    icon: LucideIcon;
    tone: Tone;
    spin?: boolean;
    title: string;
    detail: string;
}

function describe(state: UpdateState | null, current: string, checking: boolean, stale: boolean): Status {
    if (checking) {
        return {
            icon: Loader2,
            tone: 'neutral',
            spin: true,
            title: 'Checking for updates…',
            detail: 'Looking for the latest stable release.',
        };
    }
    if (!state) {
        return {
            icon: Loader2,
            tone: 'neutral',
            spin: true,
            title: 'Loading update status…',
            detail: 'Asking the panel which release it is running.',
        };
    }
    if (stale) {
        return {
            icon: RefreshCw,
            tone: 'info',
            title: 'Reload to finish',
            detail: `${tagged(current)} is installed. Reload the page to load its interface.`,
        };
    }
    if (state.update_available) {
        return {
            icon: ArrowUpCircle,
            tone: 'info',
            title: 'Update available',
            detail: state.can_update
                ? 'A new stable release is ready to install.'
                : state.blocked_reason
                  ? 'This release cannot be installed from here.'
                  : 'Ask a panel admin to install this release.',
        };
    }
    if (state.check_error) {
        return { icon: CircleAlert, tone: 'warning', title: 'Could not check for updates', detail: state.check_error };
    }
    if (!state.checked_at) {
        return { icon: Clock, tone: 'neutral', title: 'Not checked yet', detail: 'No release check has run yet.' };
    }
    return {
        icon: CircleCheck,
        tone: 'success',
        title: 'You’re up to date',
        detail: 'You are on the latest stable release.',
    };
}

function VersionStatus({
    state,
    current,
    checking,
    stale,
}: {
    state: UpdateState | null;
    current: string;
    checking: boolean;
    stale: boolean;
}) {
    const status = describe(state, current, checking, stale);
    const latest = !stale && state?.update_available ? state.latest : null;

    return (
        <section aria-label="Version status" className="shrink-0 overflow-hidden rounded-xl border bg-card">
            <div className="flex items-center gap-3 p-4">
                <IconTile icon={status.icon} tone={status.tone} spin={status.spin} />
                <div className="min-w-0" role="status">
                    <p className="text-sm font-semibold text-foreground">{status.title}</p>
                    <p className="text-xs leading-relaxed text-muted-foreground [overflow-wrap:anywhere]">
                        {status.detail}
                    </p>
                </div>
            </div>
            {latest ? (
                <div className="grid grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] items-center gap-2 px-4 pb-4">
                    <VersionTile label="Current" version={current} />
                    <ArrowRight aria-label="updates to" className="size-4 text-muted-foreground" />
                    <VersionTile label="Available" version={latest} highlight />
                </div>
            ) : (
                <dl className="flex items-center justify-between gap-3 border-t px-4 py-2.5 text-xs">
                    <dt className="text-muted-foreground">Installed version</dt>
                    <dd className="truncate font-mono font-medium text-foreground tabular-nums">{tagged(current)}</dd>
                </dl>
            )}
            {state?.checked_at && (
                <p className="border-t bg-muted/30 px-4 py-2 text-[11px] text-muted-foreground">
                    Last checked{' '}
                    <time dateTime={new Date(state.checked_at * 1000).toISOString()}>
                        {new Date(state.checked_at * 1000).toLocaleString([], {
                            dateStyle: 'medium',
                            timeStyle: 'short',
                        })}
                    </time>
                </p>
            )}
        </section>
    );
}

function AgentIcon({ state }: { state: UpdateRun['agents'][number]['state'] }) {
    if (state === 'updating') return <Loader2 className="size-3.5 animate-spin text-muted-foreground" />;
    if (state === 'failed') return <CircleAlert className="size-3.5 text-warning" />;
    if (state === 'updated' || state === 'current') return <CircleCheck className="size-3.5 text-success" />;
    return <CircleDashed className="size-3.5 text-muted-foreground" />;
}

function RunProgress({ run }: { run: UpdateRun }) {
    const unsuccessful = run.phase === 'failed' || run.phase === 'rolled_back';
    const step = STEPS.indexOf(run.phase);

    return (
        <section aria-label="Update progress" className="shrink-0 overflow-hidden rounded-xl border bg-card">
            <div className="flex items-center gap-3 p-4">
                {run.phase === 'completed' ? (
                    <IconTile icon={CircleCheck} tone="success" />
                ) : unsuccessful ? (
                    <IconTile icon={CircleAlert} tone="warning" />
                ) : (
                    <IconTile icon={Loader2} tone={run.phase === 'rolling_back' ? 'warning' : 'info'} spin />
                )}
                <div className="min-w-0">
                    <p className="text-sm font-semibold text-foreground" role="status">
                        {PHASES[run.phase]}
                    </p>
                    <p className="truncate font-mono text-xs text-muted-foreground tabular-nums">
                        {tagged(run.from_version)} → {tagged(run.to_version)}
                    </p>
                </div>
            </div>
            {step >= 0 && (
                <div aria-hidden="true" className="mx-4 mb-4 h-1 overflow-hidden rounded-full bg-muted">
                    <div
                        className="h-full rounded-full bg-primary transition-[width] duration-500"
                        style={{ width: `${((step + 1) / (STEPS.length + 1)) * 100}%` }}
                    />
                </div>
            )}
            {run.error && (
                <p className="border-t border-warning-border bg-warning-bg px-4 py-2.5 text-xs text-warning [overflow-wrap:anywhere]">
                    {run.error}
                </p>
            )}
            {run.log.length > 0 && (
                <ol className="space-y-1.5 border-t bg-muted/30 px-4 py-3 text-xs">
                    {run.log.map((entry, index) => (
                        <li key={`${entry.at}-${index}`} className="flex gap-3">
                            <time className="shrink-0 font-mono text-[11px] leading-4 text-muted-foreground/70 tabular-nums">
                                {new Date(entry.at * 1000).toLocaleTimeString()}
                            </time>
                            <span className="min-w-0 break-words text-muted-foreground">{entry.message}</span>
                        </li>
                    ))}
                </ol>
            )}
            {run.agents.length > 0 && (
                <div className="border-t">
                    <h3 className="px-4 pt-3 text-xs font-semibold text-foreground">Agents</h3>
                    <ul className="divide-y divide-border px-4 py-1">
                        {run.agents.map((agent) => (
                            <li key={agent.server_id} className="py-2 text-xs">
                                <div className="flex items-center gap-2">
                                    <AgentIcon state={agent.state} />
                                    <span className="min-w-0 flex-1 truncate font-medium text-foreground">
                                        {agent.name}
                                    </span>
                                    <span className="shrink-0 text-muted-foreground">{AGENT_STATES[agent.state]}</span>
                                </div>
                                {agent.detail && <p className="mt-0.5 pl-5.5 text-muted-foreground">{agent.detail}</p>}
                            </li>
                        ))}
                    </ul>
                </div>
            )}
        </section>
    );
}

/** Release notes are plain text with light Markdown; headings and lists are the parts worth laying out. */
function ReleaseNotes({ notes }: { notes: string }) {
    return (
        <div className="min-h-0 flex-1 space-y-1.5 overflow-y-auto px-4 py-3 text-[13px] leading-relaxed text-muted-foreground">
            {notes
                .trim()
                .split('\n')
                .map((line, index) => {
                    const heading = /^#{1,6}\s+(.*)$/.exec(line);
                    if (heading) {
                        return (
                            <h4 key={index} className="pt-2 font-semibold text-foreground first:pt-0">
                                {heading[1]}
                            </h4>
                        );
                    }
                    const item = /^\s*[-*]\s+(.*)$/.exec(line);
                    if (item) {
                        return (
                            <p key={index} className="flex gap-2.5">
                                <span
                                    aria-hidden="true"
                                    className="mt-2 size-1 shrink-0 rounded-full bg-muted-foreground/60"
                                />
                                <span className="min-w-0">{item[1]}</span>
                            </p>
                        );
                    }
                    return line.trim() ? <p key={index}>{line}</p> : null;
                })}
        </div>
    );
}

function Changelog({ version, notes }: { version: string | null; notes: string | null }) {
    return (
        <section
            aria-label="Changelog"
            className="flex min-h-[200px] min-w-0 flex-1 flex-col overflow-hidden rounded-xl border bg-card [overflow-wrap:anywhere]"
        >
            <div className="flex shrink-0 items-center justify-between gap-3 border-b px-4 py-2.5">
                <h3 className="text-xs font-semibold text-foreground">Release notes</h3>
                {version && (
                    <span className="min-w-0 truncate rounded-md border bg-muted px-1.5 py-0.5 font-mono text-[11px] text-muted-foreground">
                        {tagged(version)}
                    </span>
                )}
            </div>
            {notes?.trim() ? (
                <ReleaseNotes notes={notes} />
            ) : (
                <div className="flex flex-1 flex-col items-center justify-center px-6 py-8 text-center">
                    <FileText aria-hidden="true" className="size-5 text-muted-foreground/60" strokeWidth={1.6} />
                    <p className="mt-2 text-[13px] font-medium text-foreground">No release notes</p>
                    <p className="mt-0.5 text-xs text-muted-foreground">
                        This release was published without a changelog.
                    </p>
                </div>
            )}
        </section>
    );
}

export function UpdateSheet({ version, update }: { version: AppVersion; update: SystemUpdate }) {
    const { state, connection, busy, error, open, setOpen } = update;
    const [confirming, setConfirming] = useState(false);
    // `busy` also covers starting an update, which is not a check.
    const [checking, setChecking] = useState(false);
    const current = state?.current ?? version.current;
    const run = state?.run;
    const running = isActive(run);
    // The page's assets belong to the release it was loaded from.
    const stale = !!state && state.current !== version.current && !running;
    const canStart = !!state?.can_update && !!state.latest && !running && !stale;
    // The status card already carries the check error when there is no release to offer instead.
    const separateCheckError = state?.check_error && (state.update_available || running || stale || checking);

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
                    <SheetDescription>Keep your OpenOxide panel on the latest release.</SheetDescription>
                </SheetHeader>

                <div className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-5">
                    {connection === 'reconnecting' && (
                        <Notice tone="neutral" icon={Loader2} spin role="alert">
                            {running ? 'The panel is restarting. Reconnecting…' : 'Reconnecting to the panel…'}
                        </Notice>
                    )}
                    {connection === 'signed_out' && (
                        <Notice tone="warning" role="alert">
                            Your session ended. Reload the page and sign in to see the progress.
                        </Notice>
                    )}
                    {error && (
                        <Notice tone="danger" role="alert">
                            {error}
                        </Notice>
                    )}
                    {run && <RunProgress run={run} />}
                    {!running && (state || connection === 'ok') && (
                        <VersionStatus state={state} current={current} checking={checking} stale={stale} />
                    )}
                    {state?.blocked_reason && <Notice tone="warning">{state.blocked_reason}</Notice>}
                    {separateCheckError && <Notice tone="warning">{state.check_error}</Notice>}
                    {state?.update_available && !running && <Changelog version={state.latest} notes={state.notes} />}
                </div>

                <SheetFooter className="shrink-0 flex-col items-stretch gap-3 px-5 py-3">
                    {confirming && canStart && (
                        <p className="text-xs leading-relaxed text-muted-foreground">
                            The panel will be unavailable for a few minutes while the database is backed up and the new
                            release starts. Connected agents are updated afterwards. Deployed apps keep running.
                        </p>
                    )}
                    <div className="flex flex-wrap items-center justify-end gap-2">
                        {stale ? (
                            <Button size="sm" onClick={update.reload}>
                                <RefreshCw aria-hidden="true" />
                                Reload to finish
                            </Button>
                        ) : (
                            <>
                                {confirming && canStart ? (
                                    <Button
                                        size="sm"
                                        variant="ghost"
                                        className="mr-auto"
                                        onClick={() => setConfirming(false)}
                                    >
                                        Cancel
                                    </Button>
                                ) : (
                                    <Button
                                        size="sm"
                                        variant="outline"
                                        className="mr-auto"
                                        disabled={busy || running || connection !== 'ok'}
                                        onClick={() => {
                                            setChecking(true);
                                            void update.check().finally(() => setChecking(false));
                                        }}
                                    >
                                        <RefreshCw aria-hidden="true" className={checking ? 'animate-spin' : ''} />
                                        Check for updates
                                    </Button>
                                )}
                                {canStart && (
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
                    </div>
                </SheetFooter>
            </SheetContent>
        </Sheet>
    );
}
