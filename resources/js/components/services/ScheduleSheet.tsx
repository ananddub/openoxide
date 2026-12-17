import { router } from '@inertiajs/react';
import { Play, SquareTerminal, Terminal } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { cronError } from '../../lib/cron';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { ContainerSelect, defaultContainer } from '../shared/ContainerSelect';
import { CronScheduleInput } from '../shared/CronScheduleInput';
import { TimezoneSelect } from '../shared/TimezoneSelect';
import { Button } from '../ui/button';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { Switch } from '../ui/switch';
import { INPUT_CLS, type ScheduleItem, type ServiceDetail } from './types';
import { iconOption } from '../shared/OptionIcons';

const SHELL_OPTIONS = [iconOption('sh', 'sh', Terminal), iconOption('bash', 'bash', SquareTerminal)];

interface ScheduleFormProps {
    service: ServiceDetail;
    schedule: ScheduleItem | null;
    defaultServiceName?: string;
    onClose: () => void;
}

export function runSchedule(serviceId: number, id: number) {
    router.post(`/services/${serviceId}/schedules/${id}/run`, {}, { preserveScroll: true });
}

export function deleteSchedule(serviceId: number, id: number, onSuccess?: () => void) {
    if (!confirm('Delete this cron job? This cannot be undone.')) return;
    router.delete(`/services/${serviceId}/schedules/${id}`, {
        preserveScroll: true,
        onSuccess,
    });
}

export function ScheduleSheet({
    open,
    onOpenChange,
    ...form
}: Omit<ScheduleFormProps, 'onClose'> & {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent side="right" className="gap-0 p-0">
                <ScheduleForm {...form} onClose={() => onOpenChange(false)} />
            </SheetContent>
        </Sheet>
    );
}

function Field({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
    return (
        <div className={cn('flex min-w-0 flex-col gap-1.5', className)}>
            <span className="text-xs font-medium text-foreground">{label}</span>
            {children}
        </div>
    );
}

function ScheduleForm({ service, schedule, defaultServiceName, onClose }: ScheduleFormProps) {
    const [name, setName] = useState(schedule?.name ?? '');
    const [cronExpression, setCronExpression] = useState(schedule?.cron_expression ?? '*/15 * * * *');
    const [command, setCommand] = useState(schedule?.command ?? '');
    const [description, setDescription] = useState(schedule?.description ?? '');
    const [timezone, setTimezone] = useState(schedule?.timezone ?? 'UTC');
    const [container, setContainer] = useState(() =>
        schedule
            ? schedule.service_name || defaultContainer(service)
            : (defaultServiceName ?? defaultContainer(service)),
    );
    const [shellType, setShellType] = useState(schedule?.shell_type ?? 'sh');
    const [allReplicas, setAllReplicas] = useState(schedule?.all_replicas ?? false);
    const [enabled, setEnabled] = useState(schedule?.enabled ?? true);
    const [saving, setSaving] = useState(false);
    const onSwarm = service.deploy_mode === 'swarm' || service.compose_type?.toUpperCase() === 'STACK';

    const save = () => {
        if (!name.trim() || !command.trim()) {
            toast.error('Job name and command are required');
            return;
        }
        const invalidCron = cronError(cronExpression);
        if (invalidCron) {
            toast.error(invalidCron);
            return;
        }
        setSaving(true);
        const url = `/services/${service.id}/schedules${schedule ? `/${schedule.id}` : ''}`;
        router[schedule ? 'patch' : 'post'](
            url,
            {
                name: name.trim(),
                cron_expression: cronExpression.trim(),
                description: description.trim() || null,
                timezone: timezone === 'UTC' ? null : timezone,
                command: command.trim(),
                service_name: container.trim() || null,
                shell_type: shellType,
                ...(onSwarm ? { all_replicas: allReplicas } : {}),
                enabled,
            },
            {
                preserveScroll: true,
                onSuccess: () => onClose(),
                onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to save cron job'),
                onFinish: () => setSaving(false),
            },
        );
    };

    return (
        <>
            <SheetHeader>
                <SheetTitle>{schedule ? 'Edit Cron Job' : 'New Cron Job'}</SheetTitle>
                <SheetDescription>Schedule a recurring command in a container.</SheetDescription>
            </SheetHeader>
            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                <Field label="Job Name">
                    <input
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                        placeholder="cleanup-sessions"
                        className={INPUT_CLS}
                    />
                </Field>
                <div className="grid grid-cols-2 items-start gap-3">
                    <Field label="Schedule">
                        <CronScheduleInput value={cronExpression} onChange={setCronExpression} timezone={timezone} />
                    </Field>
                    <Field label="Time Zone">
                        <TimezoneSelect value={timezone} onChange={setTimezone} />
                    </Field>
                </div>
                <div className="grid grid-cols-2 items-start gap-3">
                    <Field label="Run In" className={container.trim() ? undefined : 'col-span-2'}>
                        <ContainerSelect service={service} value={container} onChange={setContainer} />
                    </Field>
                    {container.trim() && (
                        <Field label="Shell">
                            <SearchSelect
                                aria-label="Shell"
                                value={shellType}
                                onValueChange={(value) => setShellType(value === 'bash' ? 'bash' : 'sh')}
                                options={SHELL_OPTIONS}
                            />
                        </Field>
                    )}
                </div>
                <Field label="Command">
                    <input
                        value={command}
                        onChange={(e) => setCommand(e.target.value)}
                        placeholder="php artisan schedule:run"
                        maxLength={500}
                        className={cn(INPUT_CLS, 'font-mono')}
                    />
                </Field>
                <Field label="Description (optional)">
                    <input
                        value={description}
                        onChange={(e) => setDescription(e.target.value)}
                        placeholder="Removes expired sessions"
                        maxLength={500}
                        className={INPUT_CLS}
                    />
                </Field>
                {onSwarm && container.trim() && (
                    <div className="flex items-center justify-between gap-3 rounded-md border border-input bg-card px-3 py-2.5">
                        <div className="flex flex-col gap-0.5">
                            <span className="text-xs font-medium text-foreground">All replicas</span>
                            <span className="text-[11px] leading-snug text-muted-foreground">
                                Run in every running task on every node, not just the first.
                            </span>
                        </div>
                        <Switch aria-label="All replicas" checked={allReplicas} onCheckedChange={setAllReplicas} />
                    </div>
                )}
                <div className="flex items-center justify-between gap-3 rounded-md border border-input bg-card px-3 py-2.5">
                    <div className="flex flex-col gap-0.5">
                        <span className="text-xs font-medium text-foreground">Enabled</span>
                        <span className="text-[11px] leading-snug text-muted-foreground">
                            Run this job on its schedule.
                        </span>
                    </div>
                    <Switch aria-label="Enabled" checked={enabled} onCheckedChange={setEnabled} />
                </div>
            </div>
            <SheetFooter className="justify-between">
                <div className="flex items-center gap-2">
                    {schedule && (
                        <Button
                            type="button"
                            variant="outline"
                            size="icon"
                            className="size-9"
                            title="Run now (runs the saved settings)"
                            aria-label="Run now"
                            onClick={() => runSchedule(service.id, schedule.id)}
                        >
                            <Play className="size-4" />
                        </Button>
                    )}
                </div>
                <Button type="button" onClick={save} disabled={saving}>
                    {saving ? 'Saving…' : schedule ? 'Save changes' : 'Create Cron Job'}
                </Button>
            </SheetFooter>
        </>
    );
}
