import { router } from '@inertiajs/react';
import { Database, HardDrive, Pencil, Play } from 'lucide-react';
import { useState } from 'react';
import { cronError } from '../../lib/cron';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { composeVolumes, parseComposeServiceNames, pastedCompose } from '../shared/compose';
import { CronScheduleInput } from '../shared/CronScheduleInput';
import { ServiceIcon } from '../shared/ServiceIcon';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect, type SearchSelectOption } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import {
    type DestinationItem,
    INPUT_CLS,
    type ServiceBackupItem,
    type ServiceDetail,
    type ServiceMountItem,
} from './types';
import { destinationOption } from '../shared/ResourceIcons';

const CUSTOM_VOLUME = '__custom__';

/** Everything the backup job accepts: named volumes, and a database's own data directory. */
function volumeOptions(service: ServiceDetail, mounts: ServiceMountItem[]): SearchSelectOption[] {
    const options = new Map<string, SearchSelectOption>();
    if (service.kind === 'database') {
        const value = `/opt/openoxide/db/${service.id}/data`;
        options.set(value, {
            value,
            label: 'Database data directory',
            icon: <Database className="size-4 text-muted-foreground" />,
        });
    }
    if (service.kind === 'compose') {
        const yaml = pastedCompose(service);
        const images = new Map(parseComposeServiceNames(yaml).map((s) => [s.name, s.image]));
        for (const v of composeVolumes(yaml, service.id)) {
            options.set(v.name, {
                value: v.name,
                label: v.service ? `${v.key} · ${v.service}:${v.target}` : v.key,
                icon: v.service ? (
                    <ServiceIcon
                        key={v.name}
                        service={{ kind: 'compose', name: v.service, image: images.get(v.service) }}
                        className="size-4"
                    />
                ) : (
                    <HardDrive className="size-4 text-muted-foreground" />
                ),
            });
        }
    }
    for (const m of mounts) {
        if (m.mount_type.toLowerCase() === 'volume' && !options.has(m.source)) {
            options.set(m.source, {
                value: m.source,
                label: `${m.source} · ${m.target}`,
                icon: <HardDrive className="size-4 text-muted-foreground" />,
            });
        }
    }
    return [...options.values()];
}

export function runBackup(id: number) {
    router.post(`/service-backups/${id}/run`, {}, { preserveScroll: true });
}

export function deleteBackup(id: number, onSuccess?: () => void) {
    if (!confirm('Delete this backup rule? Scheduled backups for it stop.')) return;
    router.delete(`/service-backups/${id}`, { preserveScroll: true, onSuccess });
}

interface BackupFormProps {
    service: ServiceDetail;
    mounts: ServiceMountItem[];
    destinations: DestinationItem[];
    backup: ServiceBackupItem | null;
    onClose: () => void;
}

export function BackupSheet({
    open,
    onOpenChange,
    ...form
}: Omit<BackupFormProps, 'onClose'> & { open: boolean; onOpenChange: (open: boolean) => void }) {
    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent side="right" className="gap-0 p-0">
                <BackupForm {...form} onClose={() => onOpenChange(false)} />
            </SheetContent>
        </Sheet>
    );
}

function BackupForm({ service, mounts, destinations, backup, onClose }: BackupFormProps) {
    const volumes = volumeOptions(service, mounts);
    const [name, setName] = useState(backup?.name ?? '');
    const [picked, setPicked] = useState<string | null>(() => {
        if (!backup) return null;
        return volumes.some((v) => v.value === backup.volume_name) ? backup.volume_name : CUSTOM_VOLUME;
    });
    const [customVolume, setCustomVolume] = useState(backup?.volume_name ?? '');
    const volumeChoice = picked ?? volumes[0]?.value ?? CUSTOM_VOLUME;
    const volumeName = volumeChoice === CUSTOM_VOLUME ? customVolume : volumeChoice;
    const [prefix, setPrefix] = useState(backup?.prefix ?? '');
    const [cronExpression, setCronExpression] = useState(backup?.cron_expression ?? '0 2 * * *');
    const [keepLatest, setKeepLatest] = useState(backup ? String(backup.keep_latest || '') : '7');
    const [turnOff, setTurnOff] = useState(backup?.turn_off ?? false);
    const isDataDirectory = volumeName === `/opt/openoxide/db/${service.id}/data`;
    const [destinationId, setDestinationId] = useState(() => {
        const id = backup ? backup.destination_id : destinations[0]?.id;
        return id ? String(id) : 'none';
    });
    const [enabled, setEnabled] = useState(backup?.enabled ?? true);
    const [saving, setSaving] = useState(false);

    const save = () => {
        if (!name.trim() || !volumeName.trim()) {
            toast.error('Backup name and volume name are required');
            return;
        }
        const invalidCron = cronError(cronExpression);
        if (invalidCron) {
            toast.error(invalidCron);
            return;
        }
        if (destinationId === 'none') {
            toast.error('Select an S3 destination');
            return;
        }
        setSaving(true);
        router[backup ? 'patch' : 'post'](
            backup ? `/service-backups/${backup.id}` : `/services/${service.id}/backups`,
            {
                destination_id: Number(destinationId),
                name: name.trim(),
                volume_name: volumeName.trim(),
                prefix: prefix.trim() || null,
                cron_expression: cronExpression.trim(),
                keep_latest: Number(keepLatest) || 0,
                turn_off: turnOff && !isDataDirectory,
                enabled,
            },
            {
                preserveScroll: true,
                onSuccess: () => onClose(),
                onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to save backup rule'),
                onFinish: () => setSaving(false),
            },
        );
    };

    return (
        <>
            <SheetHeader>
                <SheetTitle>{backup ? 'Edit Volume Backup' : 'New Volume Backup'}</SheetTitle>
                <SheetDescription>Configure an automated S3 volume snapshot schedule.</SheetDescription>
            </SheetHeader>
            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                <label className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Backup Name</span>
                    <input
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                        placeholder="nightly-data"
                        className={INPUT_CLS}
                    />
                </label>
                <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Volume / Mount</span>
                    <SearchSelect
                        searchable
                        aria-label="Volume / Mount"
                        searchPlaceholder="Search volumes…"
                        value={volumeChoice}
                        onValueChange={setPicked}
                        options={[
                            ...volumes,
                            {
                                value: CUSTOM_VOLUME,
                                label: 'Custom volume name…',
                                icon: <Pencil className="size-4 text-muted-foreground" />,
                            },
                        ]}
                    />
                    {volumeChoice === CUSTOM_VOLUME ? (
                        <input
                            value={customVolume}
                            onChange={(e) => setCustomVolume(e.target.value)}
                            placeholder="app_data"
                            aria-label="Custom volume name"
                            className={cn(INPUT_CLS, 'font-mono')}
                        />
                    ) : (
                        <span className="truncate font-mono text-[11px] text-muted-foreground">{volumeName}</span>
                    )}
                </div>
                <label className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">S3 Destination</span>
                    <SearchSelect
                        searchable
                        aria-label="S3 Destination"
                        searchPlaceholder="Search destinations…"
                        placeholder={destinations.length ? 'Select a destination' : 'No S3 destinations yet'}
                        value={destinationId}
                        onValueChange={setDestinationId}
                        options={destinations.map(destinationOption)}
                    />
                </label>
                <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Schedule</span>
                    <CronScheduleInput value={cronExpression} onChange={setCronExpression} />
                </div>
                <label className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Keep Latest</span>
                    <input
                        type="number"
                        min={0}
                        max={1000}
                        value={keepLatest}
                        onChange={(e) => setKeepLatest(e.target.value)}
                        placeholder="Keeps every backup when empty"
                        className={cn(INPUT_CLS, 'font-mono')}
                    />
                </label>
                <label className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">S3 Key Prefix (optional)</span>
                    <input
                        value={prefix}
                        onChange={(e) => setPrefix(e.target.value)}
                        placeholder="backups/service"
                        className={cn(INPUT_CLS, 'font-mono')}
                    />
                </label>
                {!isDataDirectory && (
                    <label className="flex cursor-pointer items-start gap-2 text-xs font-medium text-foreground">
                        <Checkbox checked={turnOff} onCheckedChange={(c) => setTurnOff(Boolean(c))} />
                        <span className="flex flex-col gap-0.5">
                            Stop containers while backing up
                            <span className="font-normal text-muted-foreground">
                                Causes downtime, but files cannot change during the copy.
                            </span>
                        </span>
                    </label>
                )}
                <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                    <Checkbox checked={enabled} onCheckedChange={(c) => setEnabled(Boolean(c))} />
                    Enabled
                </label>
            </div>
            <SheetFooter className="justify-between">
                <div className="flex items-center gap-2">
                    {backup && (
                        <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            className="size-9"
                            title="Run now (runs the saved settings)"
                            aria-label="Run now"
                            onClick={() => runBackup(backup.id)}
                        >
                            <Play className="size-4" />
                        </Button>
                    )}
                </div>
                <Button type="button" onClick={save} disabled={saving}>
                    {saving ? 'Saving…' : backup ? 'Save changes' : 'Create Backup Rule'}
                </Button>
            </SheetFooter>
        </>
    );
}
