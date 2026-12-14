import { formatWhen } from '../../lib/deployment-format';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { LogViewer } from './LogViewer';
import { type ServiceBackupItem } from './types';

export function BackupLogSheet({ backup, onClose }: { backup: ServiceBackupItem | null; onClose: () => void }) {
    return (
        <Sheet open={!!backup} onOpenChange={(open) => !open && onClose()}>
            <SheetContent side="right" className="sm:data-[side=right]:max-w-[760px]">
                <SheetHeader>
                    <SheetTitle>Last run — {backup?.name}</SheetTitle>
                    <SheetDescription>
                        {backup?.last_status
                            ? `${backup.last_status} · ${formatWhen(backup.last_run_at)}`
                            : 'This rule has not run yet.'}
                    </SheetDescription>
                </SheetHeader>
                <div className="flex-1 overflow-y-auto px-6 py-4">
                    <LogViewer
                        logs={backup?.last_output ?? ''}
                        emptyText="No output."
                        className="overflow-hidden rounded-md border"
                        bodyClassName="max-h-[60vh]"
                    />
                </div>
            </SheetContent>
        </Sheet>
    );
}
