import { router } from '@inertiajs/react';
import { Archive, FolderSearch, HardDrive, History, Loader2, RotateCcw, Search } from 'lucide-react';
import { useState } from 'react';
import { useRetained } from '../../hooks/useRetained';
import { formatBytes } from '../shared/serviceStats';
import { formatWhen } from '../../lib/deployment-format';
import { errorMessage } from '../../lib/errorMessage';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { destinationOption } from '../shared/ResourceIcons';
import { Button } from '../ui/button';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { volumeOptions } from './backupVolumes';
import {
    type DestinationItem,
    INPUT_CLS,
    type ServiceBackupItem,
    type ServiceBackupRunItem,
    type ServiceDetail,
    type ServiceMountItem,
} from './types';
import { iconOption } from '../shared/OptionIcons';

const LAST = 'last';
const BROWSE = 'browse';

interface StoredObject {
    key: string;
    size: number;
    modified_at: string;
}

export interface RestoreTarget {
    backup: ServiceBackupItem;
    /** A history entry to restore; the last successful backup otherwise. */
    run?: ServiceBackupRunItem;
}

interface RestoreProps {
    service: ServiceDetail;
    mounts: ServiceMountItem[];
    destinations: DestinationItem[];
    backups: ServiceBackupItem[];
    runs: ServiceBackupRunItem[];
    onClose: () => void;
}

export function RestoreSheet({ target, ...props }: RestoreProps & { target: RestoreTarget | null }) {
    const shown = useRetained(target);

    return (
        <Sheet open={!!target} onOpenChange={(open) => !open && props.onClose()}>
            <SheetContent side="right" className="gap-0 p-0">
                {shown && <RestoreForm key={`${shown.backup.id}-${shown.run?.id}`} {...props} {...shown} />}
            </SheetContent>
        </Sheet>
    );
}

function RestoreForm({
    service,
    mounts,
    destinations,
    backups,
    runs,
    onClose,
    backup,
    run,
}: RestoreProps & RestoreTarget) {
    const stored = runs.filter(
        (r) => r.operation === 'backup' && r.status === 'succeeded' && !r.pruned && r.object_key,
    );
    const [source, setSource] = useState(run ? String(run.id) : backup.last_object_key ? LAST : BROWSE);
    const [destinationId, setDestinationId] = useState(String(backup.destination_id ?? destinations[0]?.id ?? ''));
    const [folder, setFolder] = useState(backup.prefix ?? '');
    const [objects, setObjects] = useState<StoredObject[]>();
    const [objectKey, setObjectKey] = useState('');
    const [volume, setVolume] = useState(backup.volume_name);
    const [database, setDatabase] = useState('');
    const [listing, setListing] = useState(false);
    const [saving, setSaving] = useState(false);

    const chosen = stored.find((r) => String(r.id) === source);
    const key = source === BROWSE ? objectKey.trim() : source === LAST ? backup.last_object_key : chosen?.object_key;
    // An encrypted object keeps a `.bin` suffix over the name of what it holds.
    const contents = key?.replace(/\.bin$/, '');
    const isArchive = !!contents?.endsWith('.tar') && !backup.compose_service;
    const volumes = volumeOptions(service, mounts);
    if (backup.volume_name && !volumes.some((v) => v.value === backup.volume_name)) {
        volumes.push(iconOption(backup.volume_name, backup.volume_name, HardDrive));
    }

    const browse = async () => {
        setListing(true);
        const query = new URLSearchParams({ destination_id: destinationId });
        if (folder.trim()) query.set('folder', folder.trim());
        try {
            const response = await fetch(`/service-backups/${backup.id}/objects?${query}`, {
                headers: { Accept: 'application/json' },
                cache: 'no-store',
            });
            const body = await response.json();
            if (!response.ok) throw new Error(errorMessage(body) ?? 'Could not list the bucket.');
            setObjects((body as { objects: StoredObject[] }).objects);
        } catch (error) {
            toast.error(error instanceof Error ? error.message : 'Could not list the bucket.');
        } finally {
            setListing(false);
        }
    };

    const restore = () => {
        if (!key) {
            toast.error('Choose a backup to restore');
            return;
        }
        const into = isArchive ? volume : ((database.trim() || backup.compose_service) ?? service.name);
        if (!confirm(`Overwrite "${into}" with ${key}?`)) return;
        setSaving(true);
        router.post(
            `/service-backups/${backup.id}/restores`,
            {
                destination_id: source === BROWSE ? Number(destinationId) || null : (chosen?.destination_id ?? null),
                object_key: source === LAST ? null : key,
                volume_name: isArchive ? volume : null,
                database_name: isArchive ? null : database.trim() || null,
            },
            {
                preserveScroll: true,
                onSuccess: () => onClose(),
                onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to queue the restore'),
                onFinish: () => setSaving(false),
            },
        );
    };

    return (
        <>
            <SheetHeader>
                <SheetTitle>Restore — {backup.name}</SheetTitle>
                <SheetDescription>Restoring overwrites the data it is loaded into.</SheetDescription>
            </SheetHeader>
            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Backup</span>
                    <SearchSelect
                        searchable
                        aria-label="Backup"
                        value={source}
                        onValueChange={setSource}
                        options={[
                            ...(backup.last_object_key ? [iconOption(LAST, 'Last successful backup', History)] : []),
                            ...stored.map((r) => ({
                                value: String(r.id),
                                label: `${backups.find((b) => b.id === r.service_backup_id)?.name ?? 'Backup'} · ${formatWhen(r.finished_at)}`,
                                icon: <Archive className="text-muted-foreground" />,
                            })),
                            iconOption(BROWSE, 'Browse a destination…', FolderSearch),
                        ]}
                    />
                    {source !== BROWSE && key && (
                        <span className="break-all font-mono text-[11px] text-muted-foreground">{key}</span>
                    )}
                </div>
                {source === BROWSE && (
                    <>
                        <div className="flex flex-col gap-1.5">
                            <span className="text-xs font-medium text-foreground">S3 Destination</span>
                            <SearchSelect
                                searchable
                                aria-label="S3 Destination"
                                value={destinationId}
                                onValueChange={(value) => {
                                    setDestinationId(value);
                                    setObjects(undefined);
                                }}
                                options={destinations.map(destinationOption)}
                            />
                        </div>
                        <label className="flex flex-col gap-1.5">
                            <span className="text-xs font-medium text-foreground">Folder (blank lists everything)</span>
                            <span className="flex gap-2">
                                <input
                                    value={folder}
                                    onChange={(e) => setFolder(e.target.value)}
                                    placeholder="database-backups"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                                <Button
                                    type="button"
                                    variant="outline"
                                    onClick={() => void browse()}
                                    disabled={listing}
                                >
                                    {listing ? (
                                        <Loader2 className="size-4 animate-spin" />
                                    ) : (
                                        <Search className="size-4" />
                                    )}
                                    List
                                </Button>
                            </span>
                        </label>
                        {objects && (
                            <div className="flex max-h-56 flex-col overflow-y-auto rounded-md border">
                                {objects.length === 0 && (
                                    <p className="p-3 text-xs text-muted-foreground">No objects found.</p>
                                )}
                                {objects.map((object) => (
                                    <button
                                        key={object.key}
                                        type="button"
                                        onClick={() => setObjectKey(object.key)}
                                        aria-pressed={objectKey === object.key}
                                        className="border-b px-3 py-2 text-left last:border-b-0 hover:bg-muted/40 aria-pressed:bg-muted"
                                    >
                                        <span className="block break-all font-mono text-[11px] text-foreground">
                                            {object.key}
                                        </span>
                                        <span className="text-[11px] text-muted-foreground">
                                            {object.modified_at} · {formatBytes(object.size)}
                                        </span>
                                    </button>
                                ))}
                            </div>
                        )}
                        <label className="flex flex-col gap-1.5">
                            <span className="text-xs font-medium text-foreground">Object Key</span>
                            <input
                                value={objectKey}
                                onChange={(e) => setObjectKey(e.target.value)}
                                placeholder="database-backups/service-1/backup-1/….dump.gz"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </label>
                    </>
                )}
                {isArchive && (
                    <div className="flex flex-col gap-1.5">
                        <span className="text-xs font-medium text-foreground">Restore into volume</span>
                        <SearchSelect
                            searchable
                            aria-label="Restore into volume"
                            value={volumes.some((v) => v.value === volume) ? volume : ''}
                            onValueChange={setVolume}
                            options={volumes}
                        />
                        <input
                            value={volume}
                            onChange={(e) => setVolume(e.target.value)}
                            aria-label="Target volume name"
                            className={cn(INPUT_CLS, 'font-mono')}
                        />
                    </div>
                )}
                {!isArchive && key && !contents?.endsWith('.rdb.gz') && (
                    <label className="flex flex-col gap-1.5">
                        <span className="text-xs font-medium text-foreground">Restore into database</span>
                        <input
                            value={database}
                            onChange={(e) => setDatabase(e.target.value)}
                            placeholder={chosen?.database_name ?? backup.database_name ?? 'Same database'}
                            className={cn(INPUT_CLS, 'font-mono')}
                        />
                        <span className="text-[11px] text-muted-foreground">
                            The database must already exist. MariaDB and MongoDB restore only into the database they
                            were taken from.
                        </span>
                    </label>
                )}
            </div>
            <SheetFooter className="justify-end">
                <Button type="button" onClick={restore} disabled={saving || !key}>
                    <RotateCcw className="size-4" />
                    {saving ? 'Queuing…' : 'Restore'}
                </Button>
            </SheetFooter>
        </>
    );
}
