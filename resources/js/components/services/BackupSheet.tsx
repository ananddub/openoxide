import { router } from '@inertiajs/react';
import { ChevronRight, Database, HardDrive, Pencil, Play } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { cronError } from '../../lib/cron';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import { CronScheduleInput } from '../shared/CronScheduleInput';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect, type SearchSelectOption } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { volumeOptions } from './backupVolumes';
import {
    type DestinationItem,
    INPUT_CLS,
    type ServiceBackupItem,
    type ServiceDetail,
    type ServiceMountItem,
} from './types';
import { destinationOption } from '../shared/ResourceIcons';
import { MariadbIcon, MongodbIcon, MysqlIcon, PostgresqlIcon } from '../icons/BrandLogos';
import { iconOption } from '../shared/OptionIcons';

const CUSTOM_VOLUME = '__custom__';

const ENGINES: SearchSelectOption[] = [
    { value: 'postgres', label: 'PostgreSQL', icon: <PostgresqlIcon className="size-4" /> },
    { value: 'mysql', label: 'MySQL', icon: <MysqlIcon className="size-4" /> },
    { value: 'mariadb', label: 'MariaDB', icon: <MariadbIcon className="size-4" /> },
    { value: 'mongo', label: 'MongoDB', icon: <MongodbIcon className="size-4" /> },
];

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
}: Omit<BackupFormProps, 'onClose'> & {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent side="right" className="gap-0 p-0">
                <BackupForm {...form} onClose={() => onOpenChange(false)} />
            </SheetContent>
        </Sheet>
    );
}

function Field({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
    return (
        <div className="flex min-w-0 flex-col gap-1.5">
            <span className="text-xs font-medium text-foreground">{label}</span>
            {children}
            {hint && <span className="text-[11px] leading-snug text-muted-foreground">{hint}</span>}
        </div>
    );
}

function Disclosure({ title, defaultOpen, children }: { title: string; defaultOpen: boolean; children: ReactNode }) {
    const [open, setOpen] = useState(defaultOpen);
    return (
        <div className="flex flex-col gap-4">
            <button
                type="button"
                aria-expanded={open}
                onClick={() => setOpen(!open)}
                className="flex w-fit cursor-pointer items-center gap-1 text-xs font-medium text-muted-foreground transition-colors hover:text-foreground"
            >
                <ChevronRight className={cn('size-3.5 transition-transform', open && 'rotate-90')} />
                {title}
            </button>
            {open && children}
        </div>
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
    const [fileName, setFileName] = useState(backup?.file_name ?? '');
    const [databaseName, setDatabaseName] = useState(backup?.database_name ?? '');
    const [mode, setMode] = useState(backup?.compose_service ? 'database' : 'volume');
    const [composeService, setComposeService] = useState(backup?.compose_service ?? '');
    const [dbType, setDbType] = useState<string>(backup?.db_type ?? 'postgres');
    const [dbUser, setDbUser] = useState(backup?.db_user ?? '');
    const [dbPassword, setDbPassword] = useState('');
    const composeDatabase = service.kind === 'compose' && mode === 'database';
    const composeServices = parseComposeServiceNames(pastedCompose(service)).map((s) => s.name);
    const dbKind = (service.db_kind ?? '').toLowerCase();
    const hasDatabaseChoice =
        composeDatabase || (service.kind === 'database' && !dbKind.includes('redis') && !dbKind.includes('libsql'));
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
        if (!name.trim() || !(composeDatabase ? composeService : volumeName).trim()) {
            toast.error(`Backup name and ${composeDatabase ? 'compose service' : 'volume name'} are required`);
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
                volume_name: composeDatabase ? null : volumeName.trim(),
                compose_service: composeDatabase ? composeService.trim() : null,
                db_type: composeDatabase ? dbType : null,
                db_user: composeDatabase ? dbUser.trim() || null : null,
                db_password: composeDatabase ? dbPassword || null : null,
                database_name: hasDatabaseChoice ? databaseName.trim() || null : null,
                prefix: prefix.trim() || null,
                file_name: fileName.trim() || null,
                cron_expression: cronExpression.trim(),
                keep_latest: Number(keepLatest) || 0,
                turn_off: turnOff && !isDataDirectory && !composeDatabase,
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

    const databaseField = (
        <Field
            label="Database Name"
            hint={composeDatabase ? undefined : "Blank uses the service's database. Only for the data directory."}
        >
            <input
                value={databaseName}
                onChange={(e) => setDatabaseName(e.target.value)}
                placeholder={composeDatabase ? 'app' : (service.db_name ?? 'Service default')}
                className={cn(INPUT_CLS, 'font-mono')}
            />
        </Field>
    );

    return (
        <>
            <SheetHeader>
                <SheetTitle>{backup ? 'Edit Backup' : 'New Backup'}</SheetTitle>
                <SheetDescription>Configure an automated S3 backup schedule.</SheetDescription>
            </SheetHeader>
            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                <Field label="Backup Name">
                    <input
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                        placeholder="nightly-data"
                        className={INPUT_CLS}
                    />
                </Field>
                {service.kind === 'compose' && (
                    <Field label="What to back up">
                        <SearchSelect
                            aria-label="What to back up"
                            value={mode}
                            onValueChange={setMode}
                            options={[
                                iconOption('volume', 'A volume', HardDrive),
                                iconOption('database', 'A database in the stack', Database),
                            ]}
                        />
                    </Field>
                )}
                {composeDatabase ? (
                    <>
                        <div className="grid grid-cols-2 gap-3">
                            <label className="flex flex-col gap-1.5">
                                <span className="text-xs font-medium text-foreground">Compose Service</span>
                                <input
                                    value={composeService}
                                    onChange={(e) => setComposeService(e.target.value)}
                                    list="compose-services"
                                    placeholder="db"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                                <datalist id="compose-services">
                                    {composeServices.map((name) => (
                                        <option key={name} value={name} />
                                    ))}
                                </datalist>
                            </label>
                            <div className="flex flex-col gap-1.5">
                                <span className="text-xs font-medium text-foreground">Database Type</span>
                                <SearchSelect
                                    aria-label="Database Type"
                                    value={dbType}
                                    onValueChange={setDbType}
                                    options={ENGINES}
                                />
                            </div>
                        </div>
                        <div className="grid grid-cols-2 gap-3">
                            <label className="flex flex-col gap-1.5">
                                <span className="text-xs font-medium text-foreground">User</span>
                                <input
                                    value={dbUser}
                                    onChange={(e) => setDbUser(e.target.value)}
                                    placeholder={dbType === 'postgres' ? 'postgres' : 'root'}
                                    disabled={dbType === 'mysql'}
                                    autoComplete="off"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </label>
                            <label className="flex flex-col gap-1.5">
                                <span className="text-xs font-medium text-foreground">
                                    {dbType === 'mysql' ? 'Root Password' : 'Password'}
                                </span>
                                <input
                                    type="password"
                                    value={dbPassword}
                                    onChange={(e) => setDbPassword(e.target.value)}
                                    placeholder={backup?.compose_service ? 'Unchanged' : ''}
                                    autoComplete="new-password"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </label>
                        </div>
                    </>
                ) : (
                    <Field label="Volume / Mount">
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
                        {volumeChoice === CUSTOM_VOLUME && (
                            <input
                                value={customVolume}
                                onChange={(e) => setCustomVolume(e.target.value)}
                                placeholder="app_data"
                                aria-label="Custom volume name"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        )}
                    </Field>
                )}
                {composeDatabase && databaseField}
                <Field label="S3 Destination">
                    <SearchSelect
                        searchable
                        aria-label="S3 Destination"
                        searchPlaceholder="Search destinations…"
                        placeholder={destinations.length ? 'Select a destination' : 'No S3 destinations yet'}
                        value={destinationId}
                        onValueChange={setDestinationId}
                        options={destinations.map(destinationOption)}
                    />
                </Field>
                <div className="grid grid-cols-[minmax(0,1fr)_7rem] items-start gap-3">
                    <Field label="Schedule">
                        <CronScheduleInput value={cronExpression} onChange={setCronExpression} />
                    </Field>
                    <Field label="Keep Latest">
                        <input
                            type="number"
                            min={0}
                            max={1000}
                            value={keepLatest}
                            onChange={(e) => setKeepLatest(e.target.value)}
                            placeholder="All"
                            className={cn(INPUT_CLS, 'font-mono')}
                        />
                    </Field>
                </div>
                <Disclosure
                    title="Advanced"
                    defaultOpen={
                        !!backup &&
                        (!!backup.prefix ||
                            !!backup.file_name ||
                            backup.turn_off ||
                            (!composeDatabase && !!backup.database_name))
                    }
                >
                    {!composeDatabase && hasDatabaseChoice && databaseField}
                    <div className="grid grid-cols-2 gap-3">
                        <Field label="S3 Key Prefix">
                            <input
                                value={prefix}
                                onChange={(e) => setPrefix(e.target.value)}
                                placeholder="backups/service"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </Field>
                        <Field label="File Name">
                            <input
                                value={fileName}
                                onChange={(e) => setFileName(e.target.value)}
                                placeholder="shop-prod"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </Field>
                    </div>
                    {!isDataDirectory && !composeDatabase && (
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
                </Disclosure>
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
