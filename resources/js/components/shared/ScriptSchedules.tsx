import { router, useForm } from '@inertiajs/react';
import { Ban, Clock, History, Pause, Pencil, Play, Plus, Server, Trash2 } from 'lucide-react';
import { type FormEvent, useState } from 'react';
import { cronError, describeCron } from '../../lib/cron';
import { CardBody, CardFooter, CardHeader, CardMenu, ConfirmDialog, ListRegion, ViewCard, ViewGrid } from '../ListKit';
import { DropdownMenuItem } from '../ui/dropdown';
import { ServerOptionIcon } from '../OsLogo';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import {
    Chip,
    DataTable,
    PaginationFooter,
    RowAction,
    RowActions,
    StatusBadge,
    TableEmpty,
    Td,
    Th,
    Tr,
    usePagination,
} from '../ui/table';
import { CronScheduleInput } from './CronScheduleInput';
import { FormErrors } from './FormErrors';
import { cancelSchedule, isScheduleActive, ScheduleHistorySheet } from './ScheduleHistorySheet';
import { WizardField } from './StepTimeline';

export interface ScriptSchedule {
    id: number;
    name: string;
    cron_expression: string;
    script: string | null;
    enabled: boolean;
    last_status: string | null;
    last_output: string | null;
    last_run_at: string | null;
    scope?: 'panel' | 'server' | 'service';
    server_id?: number | null;
}

export interface ScheduleTarget {
    id: number;
    name: string;
    is_local: boolean;
    os_info?: string | null;
}

const INPUT_CLS =
    'flex h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30';
const TEXTAREA_CLS =
    'flex w-full rounded-md border border-input bg-card px-3 py-2 font-mono text-xs text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30';

const LAST_RUN_TONE = {
    succeeded: 'success',
    failed: 'danger',
    running: 'info',
} as const;

/**
 * Cron scripts of the panel host or of one server (Dokploy's `dokploy-server` and `server`
 * schedules). `createUrl` is where new schedules are posted.
 */
export function ScriptSchedules({
    schedules,
    createUrl,
    description,
    header,
    servers,
    defaultServerId = null,
    view = 'list',
}: {
    schedules: ScriptSchedule[];
    createUrl: string;
    description?: string;
    /** Page-level layout: renders the page header and toolbar, then the schedules as a standard edge-to-edge table. */
    header?: (openCreate: () => void) => React.ReactNode;
    /** When given, the sidepanel lets the user pick where the script runs (the host or a server). */
    servers?: ScheduleTarget[];
    defaultServerId?: number | null;
    /** Layout of the schedules when `header` is given. */
    view?: 'grid' | 'list';
}) {
    const host = servers?.find((s) => s.is_local);
    const hostValue = 'host';
    const targetOf = (id: number | null | undefined) => (id && id !== host?.id ? `server:${id}` : hostValue);
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<ScriptSchedule | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<ScriptSchedule | null>(null);
    const [historyId, setHistoryId] = useState<number | null>(null);
    const pagination = usePagination(schedules, 'schedules');
    const { data, setData, transform, processing, errors, reset, clearErrors, post, patch } = useForm({
        name: '',
        cron_expression: '0 0 * * *',
        script: '',
        enabled: true,
        target: targetOf(defaultServerId),
    });

    const targetLabel = (value: string) => {
        const server = servers?.find((s) => `server:${s.id}` === value);
        return server ? server.name : `${host?.name ?? 'localhost'} (Panel)`;
    };

    const serverName = (id: number | null | undefined) => servers?.find((s) => s.id === id)?.name ?? 'Server';

    const openCreate = () => {
        setEditing(null);
        reset();
        setData('target', targetOf(defaultServerId));
        clearErrors();
        setSheetOpen(true);
    };

    const openEdit = (item: ScriptSchedule) => {
        setEditing(item);
        clearErrors();
        setData({
            name: item.name,
            cron_expression: item.cron_expression,
            script: item.script ?? '',
            enabled: item.enabled,
            target: item.scope === 'server' ? targetOf(item.server_id) : hostValue,
        });
        setSheetOpen(true);
    };

    const handleSubmit = (e: FormEvent) => {
        e.preventDefault();
        if (cronError(data.cron_expression)) return;
        const options = {
            preserveScroll: true,
            onSuccess: () => {
                reset();
                setSheetOpen(false);
            },
        };
        const serverId = data.target.startsWith('server:') ? Number(data.target.slice('server:'.length)) : null;
        transform(({ target: _target, ...form }) => (servers ? { ...form, server_id: serverId } : form));
        if (editing) patch(`/schedules/${editing.id}`, options);
        else post(createUrl, options);
    };

    const rowActions = (item: ScriptSchedule) => (
        <>
            {isScheduleActive(item.last_status) ? (
                <RowAction label="Cancel run" danger onClick={() => cancelSchedule(item.id)}>
                    <Ban className="size-3.5" />
                </RowAction>
            ) : (
                <RowAction
                    label="Run now"
                    onClick={() => router.post(`/schedules/${item.id}/run`, {}, { preserveScroll: true })}
                >
                    <Play className="size-3.5" />
                </RowAction>
            )}
            <RowAction
                label={item.enabled ? 'Pause' : 'Enable'}
                onClick={() =>
                    router.patch(`/schedules/${item.id}/enabled`, { enabled: !item.enabled }, { preserveScroll: true })
                }
            >
                <Pause className="size-3.5" />
            </RowAction>
            <RowAction label="Run history" onClick={() => setHistoryId(item.id)}>
                <History className="size-3.5" />
            </RowAction>
            <RowAction label="Edit" onClick={() => openEdit(item)}>
                <Pencil className="size-3.5" />
            </RowAction>
            <RowAction label="Delete" danger onClick={() => setDeleteTarget(item)}>
                <Trash2 className="size-3.5" />
            </RowAction>
        </>
    );

    const table = (
        <ListRegion>
            {schedules.length === 0 ? (
                <TableEmpty
                    icon={<Clock className="size-8" />}
                    title="No schedules found"
                    hint="Run backups, cleanups, or maintenance scripts on a cron schedule."
                />
            ) : view === 'grid' ? (
                <ViewGrid>
                    {schedules.map((item) => {
                        const target = item.scope === 'server' ? serverName(item.server_id) : 'localhost';
                        const running = isScheduleActive(item.last_status);
                        const dot = !item.enabled
                            ? 'bg-muted-foreground/40'
                            : item.last_status === 'failed'
                              ? 'bg-red-500'
                              : 'bg-emerald-500';
                        return (
                            <ViewCard key={item.id}>
                                <CardHeader
                                    icon={
                                        <span className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                            <Clock className="size-5" />
                                        </span>
                                    }
                                    title={item.name}
                                    subtitle={`${describeCron(item.cron_expression) ?? item.cron_expression} · ${target}`}
                                >
                                    <CardMenu
                                        label="Schedule"
                                        onEdit={() => openEdit(item)}
                                        onDelete={() => setDeleteTarget(item)}
                                    >
                                        {running ? (
                                            <DropdownMenuItem
                                                onClick={() => cancelSchedule(item.id)}
                                                className="gap-2 text-xs"
                                            >
                                                <Ban className="size-3.5" /> Cancel run
                                            </DropdownMenuItem>
                                        ) : (
                                            <DropdownMenuItem
                                                onClick={() =>
                                                    router.post(
                                                        `/schedules/${item.id}/run`,
                                                        {},
                                                        { preserveScroll: true },
                                                    )
                                                }
                                                className="gap-2 text-xs"
                                            >
                                                <Play className="size-3.5" /> Run now
                                            </DropdownMenuItem>
                                        )}
                                        <DropdownMenuItem
                                            onClick={() =>
                                                router.patch(
                                                    `/schedules/${item.id}/enabled`,
                                                    { enabled: !item.enabled },
                                                    { preserveScroll: true },
                                                )
                                            }
                                            className="gap-2 text-xs"
                                        >
                                            <Pause className="size-3.5" /> {item.enabled ? 'Pause' : 'Enable'}
                                        </DropdownMenuItem>
                                        <DropdownMenuItem
                                            onClick={() => setHistoryId(item.id)}
                                            className="gap-2 text-xs"
                                        >
                                            <History className="size-3.5" /> Run history
                                        </DropdownMenuItem>
                                    </CardMenu>
                                </CardHeader>
                                <CardBody>
                                    <div className="rounded-md border border-border/60 bg-muted/40 px-2.5 py-2">
                                        <pre
                                            title={item.script?.trim() || undefined}
                                            className="line-clamp-2 font-mono text-[11px] leading-relaxed break-words whitespace-pre-wrap text-foreground/80"
                                        >
                                            <span aria-hidden className="mr-1.5 select-none text-muted-foreground/60">
                                                $
                                            </span>
                                            {item.script?.trim() || 'No script'}
                                        </pre>
                                    </div>
                                </CardBody>
                                <CardFooter at={item.last_run_at} emptyLabel="Never run">
                                    <span aria-hidden className={`size-1.5 shrink-0 rounded-full ${dot}`} />
                                    <span className="truncate">
                                        {item.enabled ? 'Active' : 'Paused'}
                                        {item.last_status && <span className="capitalize"> · {item.last_status}</span>}
                                    </span>
                                </CardFooter>
                            </ViewCard>
                        );
                    })}
                </ViewGrid>
            ) : (
                <DataTable
                    storageKey="schedules"
                    head={
                        <>
                            <Th first>Name</Th>
                            <Th width={200} className="max-md:hidden">
                                Schedule
                            </Th>
                            <Th width={160} className="max-md:hidden">
                                Target
                            </Th>
                            <Th width={170}>Status</Th>
                            <Th align="right" width={190}>
                                Actions
                            </Th>
                        </>
                    }
                    footer={<PaginationFooter pagination={pagination} noun="schedule" />}
                >
                    {pagination.paged.map((item) => {
                        const tone = LAST_RUN_TONE[item.last_status as keyof typeof LAST_RUN_TONE] ?? 'warning';
                        return (
                            <Tr key={item.id} onClick={() => openEdit(item)}>
                                <Td first>
                                    <span className="truncate text-sm font-medium text-foreground">{item.name}</span>
                                </Td>
                                <Td className="max-md:hidden">
                                    <span
                                        title={item.cron_expression}
                                        className="truncate text-xs text-muted-foreground"
                                    >
                                        {describeCron(item.cron_expression) ?? item.cron_expression}
                                    </span>
                                </Td>
                                <Td className="max-md:hidden">
                                    <Chip>{item.scope === 'server' ? serverName(item.server_id) : 'localhost'}</Chip>
                                </Td>
                                <Td>
                                    <span className="flex items-center gap-1.5">
                                        <StatusBadge tone={item.enabled ? 'success' : 'neutral'}>
                                            {item.enabled ? 'Active' : 'Paused'}
                                        </StatusBadge>
                                        {item.last_status && (
                                            <StatusBadge tone={tone}>
                                                <span className="capitalize">{item.last_status}</span>
                                            </StatusBadge>
                                        )}
                                    </span>
                                </Td>
                                <Td align="right">
                                    <RowActions>{rowActions(item)}</RowActions>
                                </Td>
                            </Tr>
                        );
                    })}
                </DataTable>
            )}
        </ListRegion>
    );

    return (
        <>
            {header ? (
                <>
                    {header(openCreate)}
                    {table}
                </>
            ) : (
                <>
                    <div className="flex items-center justify-between gap-3 px-4 py-3">
                        <p className="text-xs text-muted-foreground">{description}</p>
                        <Button onClick={openCreate} className="h-8 shrink-0 gap-1.5 text-xs">
                            <Plus className="size-3.5" />
                            New schedule
                        </Button>
                    </div>
                    {schedules.length === 0 ? (
                        <div className="flex flex-col items-center gap-2 border-t px-6 py-10 text-center">
                            <Clock className="size-5 text-muted-foreground" />
                            <p className="text-sm font-medium text-foreground">No schedules configured</p>
                            <p className="max-w-sm text-xs text-muted-foreground">
                                Run backups, cleanups, or maintenance scripts on a cron schedule.
                            </p>
                        </div>
                    ) : (
                        <ul className="divide-y border-t">
                            {schedules.map((item) => {
                                const cron = describeCron(item.cron_expression);
                                const tone = LAST_RUN_TONE[item.last_status as keyof typeof LAST_RUN_TONE] ?? 'warning';
                                return (
                                    <li key={item.id} className="flex items-center justify-between gap-3 px-4 py-3">
                                        <div className="flex min-w-0 flex-col gap-0.5">
                                            <span className="truncate text-sm font-medium text-foreground">
                                                {item.name}
                                            </span>
                                            <span
                                                className="truncate text-xs text-muted-foreground"
                                                title={item.cron_expression}
                                            >
                                                {cron ?? item.cron_expression}
                                            </span>
                                            <span className="mt-1 flex items-center gap-1.5">
                                                <StatusBadge tone={item.enabled ? 'success' : 'neutral'}>
                                                    {item.enabled ? 'Active' : 'Paused'}
                                                </StatusBadge>
                                                {item.last_status && (
                                                    <StatusBadge tone={tone}>
                                                        <span className="capitalize">{item.last_status}</span>
                                                    </StatusBadge>
                                                )}
                                            </span>
                                        </div>
                                        <div className="flex shrink-0 items-center gap-0.5">{rowActions(item)}</div>
                                    </li>
                                );
                            })}
                        </ul>
                    )}
                </>
            )}

            <Sheet open={sheetOpen} onOpenChange={(open) => !open && setSheetOpen(false)}>
                <SheetContent>
                    <SheetHeader>
                        <SheetTitle>{editing ? `Edit ${editing.name}` : 'New schedule'}</SheetTitle>
                        <SheetDescription>Run a shell script on a cron schedule.</SheetDescription>
                    </SheetHeader>

                    <form
                        id="script-schedule-form"
                        onSubmit={handleSubmit}
                        className="flex-1 space-y-4 overflow-y-auto px-6 py-5"
                    >
                        <WizardField label="Name" required>
                            <input
                                autoFocus
                                required
                                placeholder="Nightly cleanup"
                                value={data.name}
                                onChange={(e) => setData('name', e.target.value)}
                                className={INPUT_CLS}
                            />
                        </WizardField>

                        {servers && (
                            <WizardField label="Target" required>
                                <SearchSelect
                                    aria-label="Target"
                                    searchPlaceholder="Search servers…"
                                    value={data.target}
                                    onValueChange={(v) => setData('target', v)}
                                    options={[
                                        {
                                            value: hostValue,
                                            label: targetLabel(hostValue),
                                            icon: host ? (
                                                <ServerOptionIcon server={host} />
                                            ) : (
                                                <Server className="size-4 shrink-0 text-muted-foreground" />
                                            ),
                                        },
                                        ...servers
                                            .filter((s) => !s.is_local)
                                            .map((s) => ({
                                                value: `server:${s.id}`,
                                                label: targetLabel(`server:${s.id}`),
                                                icon: <ServerOptionIcon server={s} />,
                                            })),
                                    ]}
                                />
                            </WizardField>
                        )}

                        <WizardField label="Schedule" required>
                            <CronScheduleInput
                                value={data.cron_expression}
                                onChange={(v) => setData('cron_expression', v)}
                            />
                        </WizardField>

                        <WizardField label="Script" required>
                            <textarea
                                required
                                rows={8}
                                placeholder={'#!/bin/sh\ndocker system prune -af'}
                                value={data.script}
                                onChange={(e) => setData('script', e.target.value)}
                                className={TEXTAREA_CLS}
                            />
                        </WizardField>

                        <label
                            onClick={() => setData('enabled', !data.enabled)}
                            className="flex cursor-pointer items-center gap-2.5 text-xs text-foreground select-none"
                        >
                            <Checkbox checked={data.enabled} onCheckedChange={(v) => setData('enabled', v)} />
                            Enabled
                        </label>
                    </form>

                    <FormErrors errors={errors} />
                    <SheetFooter>
                        <Button
                            type="submit"
                            form="script-schedule-form"
                            disabled={
                                processing ||
                                !data.name.trim() ||
                                !data.script.trim() ||
                                cronError(data.cron_expression) !== null
                            }
                            className="h-10 px-5"
                        >
                            {processing ? 'Saving…' : editing ? 'Save changes' : 'Create'}
                        </Button>
                    </SheetFooter>
                </SheetContent>
            </Sheet>

            <ScheduleHistorySheet
                schedule={schedules.find((s) => s.id === historyId) ?? null}
                onClose={() => setHistoryId(null)}
            />

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                title={`Delete "${deleteTarget?.name}"?`}
                description="This schedule will be removed permanently."
                confirmLabel="Delete"
                onConfirm={() => {
                    if (!deleteTarget) return;
                    router.delete(`/schedules/${deleteTarget.id}`, {
                        preserveScroll: true,
                        onSuccess: () => setDeleteTarget(null),
                    });
                }}
            />
        </>
    );
}
