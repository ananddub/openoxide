import { router } from '@inertiajs/react';
import { Archive, Loader2, RotateCcw } from 'lucide-react';
import { useEffect, useState } from 'react';
import { formatWhen } from '../../lib/deployment-format';
import { Button } from '../ui/button';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { LogViewer } from './LogViewer';
import { type ServiceBackupItem } from './types';

interface RestorePoint {
    key: string;
    size: number;
    modified: string;
}

function formatSize(bytes: number): string {
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    const unit = Math.min(Math.floor(Math.log2(Math.max(bytes, 1)) / 10), units.length - 1);
    return `${(bytes / 1024 ** unit).toFixed(unit ? 1 : 0)} ${units[unit]}`;
}

function RestoreForm({ backup, onClose }: { backup: ServiceBackupItem; onClose: () => void }) {
    const [points, setPoints] = useState<RestorePoint[]>();
    const [error, setError] = useState('');
    const [picked, setPicked] = useState('');
    const [saving, setSaving] = useState(false);
    const selected = picked || points?.[0]?.key || '';

    useEffect(() => {
        let current = true;
        fetch(`/service-backups/${backup.id}/restores`, { headers: { Accept: 'application/json' }, cache: 'no-store' })
            .then(async (response) => {
                const body = await response.json();
                if (!response.ok) throw new Error(body.message);
                if (current) setPoints(body as RestorePoint[]);
            })
            .catch((e: Error) => current && setError(e.message || 'Could not list the backups.'));
        return () => {
            current = false;
        };
    }, [backup.id]);

    const restore = () => {
        if (!confirm(`Overwrite "${backup.volume_name}" with this backup? Current data is replaced.`)) return;
        setSaving(true);
        router.post(
            `/service-backups/${backup.id}/restores`,
            { object_key: selected },
            { preserveScroll: true, onSuccess: onClose, onFinish: () => setSaving(false) },
        );
    };

    return (
        <>
            <SheetHeader>
                <SheetTitle>Restore — {backup.name}</SheetTitle>
                <SheetDescription>
                    Containers using {backup.volume_name} are stopped while it is restored.
                </SheetDescription>
            </SheetHeader>
            <div className="flex flex-1 flex-col gap-3 overflow-y-auto px-6 py-6">
                {error && <p className="text-xs text-destructive">{error}</p>}
                {!points && !error && (
                    <p className="flex items-center gap-2 text-xs text-muted-foreground">
                        <Loader2 className="size-3.5 animate-spin" /> Listing backups…
                    </p>
                )}
                {points?.length === 0 && <p className="text-xs text-muted-foreground">No backups in storage yet.</p>}
                {points && points.length > 0 && (
                    <div className="flex flex-col gap-1.5">
                        <span className="text-xs font-medium text-foreground">Backup File</span>
                        <SearchSelect
                            searchable
                            aria-label="Backup File"
                            searchPlaceholder="Search backups…"
                            value={selected}
                            onValueChange={setPicked}
                            options={points.map((point) => ({
                                value: point.key,
                                label: `${point.modified} · ${formatSize(point.size)}`,
                                icon: <Archive className="size-4 text-muted-foreground" />,
                            }))}
                        />
                        <span className="break-all font-mono text-[11px] text-muted-foreground">{selected}</span>
                    </div>
                )}
            </div>
            <SheetFooter>
                <Button type="button" onClick={restore} disabled={!selected || saving} className="gap-1.5">
                    <RotateCcw className="size-3.5" /> {saving ? 'Queueing…' : 'Restore'}
                </Button>
            </SheetFooter>
        </>
    );
}

export function RestoreSheet({ backup, onClose }: { backup: ServiceBackupItem | null; onClose: () => void }) {
    return (
        <Sheet open={!!backup} onOpenChange={(open) => !open && onClose()}>
            <SheetContent side="right" className="gap-0 p-0">
                {backup && <RestoreForm backup={backup} onClose={onClose} />}
            </SheetContent>
        </Sheet>
    );
}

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
