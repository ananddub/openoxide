import { Head, Link, router, useForm } from '@inertiajs/react';
import { Loader2, Play } from 'lucide-react';
import { type FormEvent } from 'react';
import { SectionHeader } from '../components/ListKit';
import { CronScheduleInput } from '../components/shared/CronScheduleInput';
import { WizardField } from '../components/shared/StepTimeline';
import { Button } from '../components/ui/button';
import { Checkbox } from '../components/ui/checkbox';
import { SearchSelect } from '../components/ui/search-select';
import { destinationOption } from '../components/shared/ResourceIcons';

interface Destination {
    id: number;
    name: string;
    bucket: string;
    provider?: string | null;
    encryption_enabled: boolean;
}

interface Backup {
    destination_id: number;
    prefix: string | null;
    cron_expression: string;
    keep_latest: number;
    enabled: boolean;
    include_app_key: boolean;
    last_status: 'queued' | 'running' | 'succeeded' | 'failed' | 'cancelled' | null;
    last_output: string | null;
    last_object_key: string | null;
    last_run_at: string | null;
}

const INPUT =
    'h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none';

function Toggle({
    id,
    label,
    hint,
    checked,
    onChange,
    disabled,
}: {
    id: string;
    label: string;
    hint: string;
    checked: boolean;
    onChange: (checked: boolean) => void;
    disabled?: boolean;
}) {
    return (
        <div className="flex items-start gap-2.5">
            <Checkbox id={id} className="mt-0.5" checked={checked} onCheckedChange={onChange} disabled={disabled} />
            <label htmlFor={id} className="flex flex-col gap-1 text-xs">
                <span className="font-semibold text-foreground">{label}</span>
                <span className="text-muted-foreground">{hint}</span>
            </label>
        </div>
    );
}

/** How to get an archive back. The panel cannot replace its own database while running, so this is manual. */
function RestoreGuide({ objectKey, destination }: { objectKey: string; destination?: Destination }) {
    const encrypted = objectKey.endsWith('.bin');
    const bucket = destination?.bucket ?? '<bucket>';
    const download = encrypted
        ? `rclone config create s3 s3 provider=Other access_key_id=<key> secret_access_key=<secret> endpoint=<endpoint>
rclone config create vault crypt remote=s3:${bucket} filename_encryption=off password=<encryption key> --obscure
rclone copyto vault:${objectKey.slice(0, -'.bin'.length)} panel.tar.gz`
        : `rclone config create s3 s3 provider=Other access_key_id=<key> secret_access_key=<secret> endpoint=<endpoint>
rclone copyto s3:${bucket}/${objectKey} panel.tar.gz`;

    return (
        <section className="flex flex-col gap-3 rounded-xl border bg-card p-5 text-xs">
            <h4 className="text-sm font-semibold text-foreground">Download and restore</h4>
            <p className="text-muted-foreground">
                1. On any machine with rclone, download the latest archive
                {encrypted && ' and decrypt it with the destination’s encryption key'}:
            </p>
            <pre className="overflow-x-auto rounded-md bg-muted p-3 font-mono">{download}</pre>
            <p className="text-muted-foreground">
                2. Stop the panel: <code className="font-mono">systemctl stop openoxide</code> for a binary install, or{' '}
                <code className="font-mono">docker compose stop panel</code> for Docker.
            </p>
            <p className="text-muted-foreground">
                3. Extract the archive into an empty directory. Copy everything except{' '}
                <code className="font-mono">database/</code> and <code className="font-mono">app.key</code> into the
                storage directory (<code className="font-mono">/opt/openoxide/storage</code>, or the{' '}
                <code className="font-mono">openoxide_storage</code> volume).
            </p>
            <p className="text-muted-foreground">
                4. In the storage directory, delete <code className="font-mono">database.sqlite-wal</code> and{' '}
                <code className="font-mono">database.sqlite-shm</code>, then copy the files in{' '}
                <code className="font-mono">database/</code> there.
            </p>
            <p className="text-muted-foreground">
                5. Set <code className="font-mono">APP_KEY</code> in <code className="font-mono">.env</code> to the
                value in <code className="font-mono">app.key</code> (or the key you saved yourself), then start the
                panel. Without the original key, stored secrets cannot be decrypted.
            </p>
        </section>
    );
}

export default function PanelBackup({ destinations, backup }: { destinations: Destination[]; backup: Backup | null }) {
    const { data, setData, put, processing, errors } = useForm({
        destination_id: backup?.destination_id ?? destinations[0]?.id ?? 0,
        prefix: backup?.prefix ?? '',
        cron_expression: backup?.cron_expression ?? '0 3 * * *',
        keep_latest: backup?.keep_latest ?? 7,
        enabled: backup?.enabled ?? true,
        include_app_key: backup?.include_app_key ?? false,
    });
    const destination = destinations.find((d) => d.id === data.destination_id);
    const running = backup?.last_status === 'queued' || backup?.last_status === 'running';

    const submit = (e: FormEvent) => {
        e.preventDefault();
        put('/settings/panel-backup', { preserveScroll: true });
    };

    return (
        <>
            <Head title="Panel Backup" />
            <SectionHeader
                title="Panel Backup"
                description="Back up OpenOxide’s own SQLite database and storage directory to S3."
                action={
                    backup && (
                        <>
                            <Button variant="ghost" className="h-9" onClick={() => router.reload()}>
                                Refresh
                            </Button>
                            <Button
                                className="h-9 gap-1.5"
                                disabled={running}
                                onClick={() => router.post('/settings/panel-backup/runs', {}, { preserveScroll: true })}
                            >
                                {running ? (
                                    <Loader2 className="size-3.5 animate-spin" />
                                ) : (
                                    <Play className="size-3.5" />
                                )}
                                {running ? 'Backing up…' : 'Back up now'}
                            </Button>
                        </>
                    )
                }
            />

            <div className="flex w-full max-w-2xl flex-col gap-6 pb-6">
                {destinations.length === 0 ? (
                    <p className="rounded-xl border bg-card p-5 text-sm text-muted-foreground">
                        <Link href="/destinations" className="font-semibold text-primary">
                            Add an S3 destination
                        </Link>{' '}
                        to back up the panel.
                    </p>
                ) : (
                    <form onSubmit={submit} className="flex flex-col gap-5 rounded-xl border bg-card p-5">
                        <WizardField label="Destination" required error={errors.destination_id}>
                            <SearchSelect
                                aria-label="S3 Destination"
                                searchPlaceholder="Search destinations…"
                                value={String(data.destination_id)}
                                onValueChange={(value) => {
                                    const next = destinations.find((d) => d.id === Number(value));
                                    setData((prev) => ({
                                        ...prev,
                                        destination_id: Number(value),
                                        include_app_key: prev.include_app_key && !!next?.encryption_enabled,
                                    }));
                                }}
                                searchable
                                options={destinations.map((d) => ({
                                    ...destinationOption(d),
                                    label: d.encryption_enabled ? `${d.name} (encrypted)` : d.name,
                                }))}
                            />
                        </WizardField>

                        {destination && !destination.encryption_enabled && (
                            <p className="rounded-md bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-400">
                                This destination does not encrypt. The archive holds private keys in readable form; turn
                                on encryption for it under S3 Destinations.
                            </p>
                        )}

                        <WizardField label="Prefix" htmlFor="pb-prefix" optional error={errors.prefix}>
                            <input
                                id="pb-prefix"
                                value={data.prefix}
                                onChange={(e) => setData('prefix', e.target.value)}
                                placeholder="openoxide"
                                className={INPUT}
                            />
                        </WizardField>

                        <WizardField label="Schedule (UTC)" required error={errors.cron_expression}>
                            <CronScheduleInput
                                value={data.cron_expression}
                                onChange={(value) => setData('cron_expression', value)}
                            />
                        </WizardField>

                        <WizardField
                            label="Backups to keep"
                            htmlFor="pb-keep"
                            error={errors.keep_latest}
                            hint="0 keeps every backup."
                        >
                            <input
                                id="pb-keep"
                                type="number"
                                min={0}
                                max={365}
                                value={data.keep_latest}
                                onChange={(e) => setData('keep_latest', Number(e.target.value))}
                                className={INPUT}
                            />
                        </WizardField>

                        <Toggle
                            id="pb-enabled"
                            label="Run on schedule"
                            hint="Off keeps the settings for manual runs only."
                            checked={data.enabled}
                            onChange={(checked) => setData('enabled', checked)}
                        />
                        <Toggle
                            id="pb-key"
                            label="Include APP_KEY"
                            hint="Makes the archive restorable on its own. Needs an encrypting destination."
                            checked={data.include_app_key}
                            onChange={(checked) => setData('include_app_key', checked)}
                            disabled={!destination?.encryption_enabled}
                        />
                        {errors.include_app_key && <p className="text-xs text-red-600">{errors.include_app_key}</p>}

                        <Button type="submit" className="self-start" disabled={processing || !destination}>
                            {processing ? 'Saving…' : 'Save'}
                        </Button>
                    </form>
                )}

                {backup?.last_status && (
                    <section className="flex flex-col gap-2 rounded-xl border bg-card p-5 text-xs">
                        <h4 className="text-sm font-semibold text-foreground">
                            Last run: <span className="capitalize">{backup.last_status}</span>
                        </h4>
                        {backup.last_run_at && (
                            <p className="text-muted-foreground">{new Date(backup.last_run_at).toLocaleString()}</p>
                        )}
                        {backup.last_output && (
                            <pre className="overflow-x-auto rounded-md bg-muted p-3 font-mono whitespace-pre-wrap">
                                {backup.last_output}
                            </pre>
                        )}
                    </section>
                )}

                {backup?.last_object_key && (
                    <RestoreGuide
                        objectKey={backup.last_object_key}
                        destination={destinations.find((d) => d.id === backup.destination_id)}
                    />
                )}
            </div>
        </>
    );
}
