import { RotateCcw } from 'lucide-react';
import { useRetained } from '../../hooks/useRetained';
import { formatBytes } from '../shared/serviceStats';
import { formatDuration, formatWhen, fullDate } from '../../lib/deployment-format';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { StatusBadge } from '../ui/table';
import { type ServiceBackupItem, type ServiceBackupRunItem } from './types';

const TONE = {
    queued: 'warning',
    running: 'info',
    succeeded: 'success',
    failed: 'danger',
    cancelled: 'neutral',
} as const;

export function BackupHistorySheet({
    backup,
    runs,
    onRestore,
    onClose,
}: {
    backup: ServiceBackupItem | null;
    runs: ServiceBackupRunItem[];
    onRestore: (run: ServiceBackupRunItem) => void;
    onClose: () => void;
}) {
    const shown = useRetained(backup);
    const rows = runs.filter((run) => run.service_backup_id === shown?.id);

    return (
        <Sheet open={!!backup} onOpenChange={(open) => !open && onClose()}>
            <SheetContent side="right" className="sm:data-[side=right]:max-w-[760px]">
                <SheetHeader>
                    <SheetTitle>Run history — {shown?.name}</SheetTitle>
                    <SheetDescription>Backups and restores of this rule, newest first.</SheetDescription>
                </SheetHeader>
                <div className="flex-1 space-y-3 overflow-y-auto px-6 py-4">
                    {rows.length === 0 && <p className="text-xs text-muted-foreground">No runs yet.</p>}
                    {rows.map((run) => (
                        <div key={run.id} data-testid="backup-run" className="rounded-lg border bg-card p-3">
                            <div className="flex items-center justify-between gap-2">
                                <span className="flex items-center gap-2">
                                    <StatusBadge tone={TONE[run.status]}>
                                        <span className="capitalize">{run.status}</span>
                                    </StatusBadge>
                                    <span className="text-xs font-medium text-foreground capitalize">
                                        {run.operation}
                                    </span>
                                </span>
                                {run.operation === 'backup' && run.status === 'succeeded' && !run.pruned && (
                                    <Button type="button" variant="outline" size="sm" onClick={() => onRestore(run)}>
                                        <RotateCcw /> Restore
                                    </Button>
                                )}
                            </div>
                            <dl className="mt-2 grid grid-cols-2 gap-x-3 gap-y-1 text-xs text-muted-foreground">
                                <div title={fullDate(run.started_at ?? run.created_at)}>
                                    Started: {formatWhen(run.started_at ?? run.created_at)}
                                </div>
                                <div>Duration: {formatDuration(run.started_at, run.finished_at)}</div>
                                <div>Size: {run.size_bytes === null ? '—' : formatBytes(run.size_bytes)}</div>
                                <div>{run.database_name ? `Database: ${run.database_name}` : run.volume_name}</div>
                            </dl>
                            {run.object_key && (
                                <p className="mt-1 break-all font-mono text-[11px] text-muted-foreground">
                                    {run.object_key}
                                    {run.pruned && ' (removed by retention)'}
                                </p>
                            )}
                            {run.output && (
                                <pre className="mt-2 max-h-40 overflow-auto rounded-md border bg-muted/30 p-2 text-[11px] whitespace-pre-wrap">
                                    {run.output}
                                </pre>
                            )}
                        </div>
                    ))}
                </div>
            </SheetContent>
        </Sheet>
    );
}
