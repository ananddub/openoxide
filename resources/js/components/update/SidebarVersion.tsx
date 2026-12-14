import { ArrowUpCircle, ArrowUpRight, Check, ChevronRight, Info } from 'lucide-react';
import { tagged } from './useSystemUpdate';

export interface AppVersion {
    current: string;
    latest: string | null;
    updateAvailable: boolean;
}

export function SidebarVersion({
    version,
    collapsed,
    onOpen,
}: {
    version: AppVersion;
    collapsed?: boolean;
    onOpen: () => void;
}) {
    const { current, latest, updateAvailable } = version;
    // Without a release to compare against (never checked, or the check failed) we cannot claim "up to date".
    const upToDate = !updateAvailable && latest !== null;
    const label = updateAvailable
        ? `Update available: ${latest}`
        : `OpenOxide ${current}${upToDate ? ', up to date' : ''}, view release details`;

    const dot = (
        <span
            className={`size-1.5 shrink-0 rounded-full ${upToDate ? 'bg-emerald-500/80' : 'bg-muted-foreground/40'}`}
        />
    );

    let content;
    let shape;
    if (collapsed) {
        const Icon = updateAvailable ? ArrowUpCircle : upToDate ? Check : Info;
        shape = `relative mx-auto flex size-9 items-center justify-center rounded-lg ${
            updateAvailable
                ? 'border border-border/60 bg-gradient-to-b from-muted/50 to-muted/20 text-primary shadow-sm hover:border-border'
                : 'text-muted-foreground hover:bg-sidebar-accent/50 hover:text-foreground'
        }`;
        content = (
            <>
                <Icon className="size-4" strokeWidth={1.7} />
                {updateAvailable && (
                    <span className="absolute -top-0.5 -right-0.5 size-2 rounded-full bg-emerald-500 ring-2 ring-sidebar" />
                )}
            </>
        );
    } else if (updateAvailable) {
        shape =
            'relative block w-full overflow-hidden rounded-xl border border-border/60 bg-gradient-to-b from-muted/50 to-muted/20 p-3 text-left shadow-sm hover:border-border';
        content = (
            <>
                <span className="pointer-events-none absolute -top-6 -right-6 h-20 w-20 rounded-full bg-primary/15 blur-2xl" />
                <span className="relative block min-w-0">
                    <span className="flex items-center gap-1.5">
                        <span className="truncate text-xs font-medium text-foreground">Update available</span>
                        <span className="size-1.5 shrink-0 rounded-full bg-emerald-500" />
                    </span>
                    <span className="block truncate font-mono text-[11px] text-muted-foreground tabular-nums">
                        {tagged(current)} → {latest && tagged(latest)}
                    </span>
                </span>
                <span className="relative mt-2.5 flex h-7 w-full items-center justify-center gap-1.5 rounded-md bg-primary px-2 text-xs font-medium text-primary-foreground transition-colors group-hover:bg-primary/90">
                    <span className="truncate">{latest ? `Update to ${tagged(latest)}` : 'View update'}</span>
                    <ArrowUpRight className="size-3.5 shrink-0" />
                </span>
            </>
        );
    } else {
        shape = 'flex h-8 w-full items-center gap-2.5 rounded-lg px-2 text-left hover:bg-sidebar-accent/50';
        content = (
            <>
                <span className="flex size-4 shrink-0 items-center justify-center">{dot}</span>
                <span className="min-w-0 flex-1 truncate font-mono text-[11px] text-muted-foreground transition-colors group-hover:text-foreground">
                    {tagged(current)}
                </span>
                {upToDate && (
                    <span className="shrink-0 text-[11px] text-muted-foreground/70 group-hover:hidden group-focus-visible:hidden">
                        Up to date
                    </span>
                )}
                <ChevronRight
                    className={`size-3.5 shrink-0 text-muted-foreground ${upToDate ? 'hidden group-hover:block group-focus-visible:block' : ''}`}
                    strokeWidth={1.7}
                />
            </>
        );
    }

    return (
        <div className={`shrink-0 pb-3 ${collapsed ? 'px-2' : 'px-3'}`}>
            <button
                type="button"
                onClick={onOpen}
                title={label}
                aria-label={label}
                className={`group cursor-pointer transition-all outline-none focus-visible:ring-2 focus-visible:ring-ring/40 ${shape}`}
            >
                {content}
            </button>
        </div>
    );
}
