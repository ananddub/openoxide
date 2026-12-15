import { useRetained } from '../../hooks/useRetained';
import { formatWhen } from '../../lib/deployment-format';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { LogViewer } from './LogViewer';
import { type ServiceBackupItem } from './types';

export function BackupLogSheet({ backup, onClose }: { backup: ServiceBackupItem | null; onClose: () => void }) {
    const shown = useRetained(backup);

    return (
        <Sheet open={!!backup} onOpenChange={(open) => !open && onClose()}>
            <SheetContent side="right" className="sm:data-[side=right]:max-w-[760px]">
                <SheetHeader>
                    <SheetTitle>Last run — {shown?.name}</SheetTitle>
                    <SheetDescription>
                        {shown?.last_status
                            ? `${shown.last_status} · ${formatWhen(shown.last_run_at)}`
                            : 'This rule has not run yet.'}
                    </SheetDescription>
                </SheetHeader>
                <div className="flex-1 overflow-y-auto px-6 py-4">
                    <LogViewer
                        logs={shown?.last_output ?? ''}
                        emptyText="No output."
                        className="overflow-hidden rounded-md border"
                        bodyClassName="max-h-[60vh]"
                    />
                </div>
            </SheetContent>
        </Sheet>
    );
}
