import { router } from '@inertiajs/react';
import { Play } from 'lucide-react';
import { useState } from 'react';
import { cronError } from '../../lib/cron';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { ContainerSelect, defaultContainer } from '../shared/ContainerSelect';
import { CronScheduleInput } from '../shared/CronScheduleInput';
import { TimezoneSelect } from '../shared/TimezoneSelect';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { INPUT_CLS, type ScheduleItem, type ServiceDetail } from './types';

const SHELL_OPTIONS = [
    { value: 'sh', label: 'sh' },
    { value: 'bash', label: 'bash' },
];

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

function ScheduleForm({ service, schedule, defaultServiceName, onClose }: ScheduleFormProps) {
    const [name, setName] = useState(schedule?.name ?? '');
    const [cronExpression, setCronExpression] = useState(schedule?.cron_expression ?? '*/15 * * * *');
    const [command, setCommand] = useState(schedule?.command ?? '');
    const [description, setDescription] = useState(schedule?.description ?? '');
    const [timezone, setTimezone] = useState(schedule?.timezone ?? 'UTC');
    const [container, setContainer] = useState(() =>
        schedule ? (schedule.service_name ?? '') : (defaultServiceName ?? defaultContainer(service)),
    );
    const [shellType, setShellType] = useState(schedule?.shell_type ?? 'sh');
    const [enabled, setEnabled] = useState(schedule?.enabled ?? true);
    const [saving, setSaving] = useState(false);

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
                <SheetDescription>Schedule a recurring command in a container or on the server.</SheetDescription>
            </SheetHeader>
            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                <label className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Job Name</span>
                    <input
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                        placeholder="cleanup-sessions"
                        className={INPUT_CLS}
                    />
                </label>
                <label className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Description (optional)</span>
                    <input
                        value={description}
                        onChange={(e) => setDescription(e.target.value)}
                        placeholder="Removes expired sessions"
                        maxLength={500}
                        className={INPUT_CLS}
                    />
                </label>
                <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Schedule</span>
                    <CronScheduleInput value={cronExpression} onChange={setCronExpression} timezone={timezone} />
                </div>
                <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Time Zone</span>
                    <TimezoneSelect value={timezone} onChange={setTimezone} />
                </div>
                <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Run In</span>
                    <ContainerSelect service={service} value={container} onChange={setContainer} />
                </div>
                {container.trim() && (
                    <div className="flex flex-col gap-1.5">
                        <span className="text-xs font-medium text-foreground">Shell</span>
                        <SearchSelect
                            aria-label="Shell"
                            value={shellType}
                            onValueChange={(value) => setShellType(value === 'bash' ? 'bash' : 'sh')}
                            options={SHELL_OPTIONS}
                        />
                    </div>
                )}
                <label className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Command</span>
                    <input
                        value={command}
                        onChange={(e) => setCommand(e.target.value)}
                        placeholder="php artisan schedule:run"
                        maxLength={500}
                        className={cn(INPUT_CLS, 'font-mono')}
                    />
                </label>
                <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                    <Checkbox checked={enabled} onCheckedChange={(c) => setEnabled(Boolean(c))} />
                    Enabled
                </label>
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
