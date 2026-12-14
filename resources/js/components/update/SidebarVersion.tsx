import { ArrowUpCircle } from 'lucide-react';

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
    const label = version.updateAvailable
        ? `Update available: ${version.latest}`
        : `OpenOxide ${version.current}, view release details`;

    return (
        <div className={`shrink-0 pb-3 ${collapsed ? 'px-2' : 'px-3'}`}>
            <button
                type="button"
                onClick={onOpen}
                title={label}
                aria-label={label}
                className={`flex h-8 w-full cursor-pointer items-center rounded-md text-xs text-muted-foreground transition-colors outline-none hover:bg-sidebar-accent/50 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40 ${collapsed ? 'justify-center' : 'justify-between gap-2 px-2'}`}
            >
                {!collapsed && <span className="truncate tabular-nums">{version.current}</span>}
                {version.updateAvailable &&
                    (collapsed ? (
                        <ArrowUpCircle className="size-4 text-emerald-600 dark:text-emerald-400" strokeWidth={1.7} />
                    ) : (
                        <span className="shrink-0 rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-700 dark:text-emerald-400">
                            Update
                        </span>
                    ))}
                {collapsed && !version.updateAvailable && (
                    <span className="size-1.5 rounded-full bg-muted-foreground/40" />
                )}
            </button>
        </div>
    );
}
