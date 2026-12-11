import { router } from '@inertiajs/react';
import { Ban, Calendar, History, Pause, Play, Plus, Power, RefreshCw, Search, Trash2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { describeCron } from '../../lib/cron';
import { cn } from '../../lib/utils';
import {
    RowTile,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    ViewCard,
    CardHeader,
    CardBody,
    CardFooter,
    CardMenu,
    ViewGrid,
    ViewToggle,
    FilterMenu,
    ClearFilters,
} from '../ListKit';
import { cancelSchedule, isScheduleActive, ScheduleHistorySheet } from '../shared/ScheduleHistorySheet';
import { deleteSchedule, runSchedule, ScheduleSheet } from './ScheduleSheet';
import { ListEmpty } from './SettingsSheet';
import { Button } from '../ui/button';
import { DropdownMenuItem } from '../ui/dropdown';
import { type ScheduleItem, type ServiceDetail } from './types';
import {
    DataTable,
    PaginationFooter,
    Th,
    Tr,
    Td,
    usePagination,
    CellTitle,
    CellIcon,
    RowActions,
    StatusBadge,
} from '../ui/table';

function StatusChip({ enabled }: { enabled: boolean }) {
    return (
        <span
            className={cn(
                'shrink-0 rounded-md px-1.5 py-0.5 text-[10px] font-medium',
                enabled
                    ? 'bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
                    : 'bg-foreground/[0.05] text-muted-foreground',
            )}
        >
            {enabled ? 'Active' : 'Paused'}
        </span>
    );
}

function TextChip({ expression }: { expression: string }) {
    return (
        <span className="shrink-0 rounded-md bg-foreground/[0.05] px-1.5 py-0.5 font-mono text-[10px] font-medium text-muted-foreground">
            {expression}
        </span>
    );
}

function ScheduleChip({ cron }: { cron: string }) {
    return (
        <span
            title={`Cron: ${cron} (UTC)`}
            className="shrink-0 rounded-md bg-foreground/[0.05] px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground"
        >
            {describeCron(cron) ?? cron}
        </span>
    );
}

function JobTile() {
    return (
        <RowTile>
            <Calendar className="size-4" />
        </RowTile>
    );
}

export function SchedulesTab({ service, schedules }: { service: ServiceDetail; schedules: ScheduleItem[] }) {
    const [query, setQuery] = useState('');
    const [stateFilter, setStateFilter] = useState('all');
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [historyId, setHistoryId] = useState<number | null>(null);

    const q = query.trim().toLowerCase();
    const visible = useMemo(
        () =>
            schedules.filter(
                (s) =>
                    (stateFilter === 'all' || s.enabled === (stateFilter === 'active')) &&
                    [s.name, s.command, s.cron_expression, s.service_name]
                        .filter(Boolean)
                        .join(' ')
                        .toLowerCase()
                        .includes(q),
            ),
        [schedules, q, stateFilter],
    );

    const pagination = usePagination(visible, 'service-schedules');

    const jobActions = (job: ScheduleItem) => (
        <>
            {isScheduleActive(job.last_status) ? (
                <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    title="Cancel run"
                    onClick={() => cancelSchedule(job.id)}
                    className="h-8 gap-1.5 text-xs text-destructive"
                >
                    <Ban className="size-3.5" /> Cancel
                </Button>
            ) : (
                <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    title="Run now"
                    onClick={() => runSchedule(service.id, job.id)}
                    className="h-8 gap-1.5 text-xs text-muted-foreground hover:text-foreground"
                >
                    <Play className="size-3.5" /> Run
                </Button>
            )}
            <Button
                type="button"
                variant="ghost"
                size="icon"
                title="Run history"
                onClick={() => setHistoryId(job.id)}
                className="size-8 text-muted-foreground hover:text-foreground"
            >
                <History className="size-4" />
            </Button>
            <Button
                type="button"
                variant="ghost"
                size="icon"
                title={job.enabled ? 'Pause job' : 'Resume job'}
                onClick={() =>
                    router.patch(
                        `/services/${service.id}/schedules/${job.id}/enabled`,
                        { enabled: !job.enabled },
                        { preserveScroll: true },
                    )
                }
                className="size-8 text-muted-foreground hover:text-foreground"
            >
                {job.enabled ? <Pause className="size-4" /> : <Power className="size-4" />}
            </Button>
            <Button
                type="button"
                variant="ghost"
                size="icon"
                title="Delete job"
                onClick={() => deleteSchedule(service.id, job.id)}
                className="size-8 text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
            >
                <Trash2 className="size-4" />
            </Button>
        </>
    );

    const createButton = (
        <Button type="button" onClick={() => setSheetOpen(true)} className="h-9 gap-1.5">
            <Plus className="size-3.5" /> New Cron Job
        </Button>
    );

    return (
        <div className="flex min-h-0 w-full flex-1 flex-col gap-5">
            <SectionHeader
                title="Schedules"
                description="Cron jobs that run in this service's containers or on its server."
                action={
                    <>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            onClick={() => router.reload({ only: ['schedules'] })}
                            title="Refresh"
                            className="size-9 text-muted-foreground hover:text-foreground"
                        >
                            <RefreshCw className="size-4" />
                        </Button>
                        {createButton}
                    </>
                }
            />

            <Toolbar action={<ViewToggle view={view} onChange={setView} />}>
                <ToolbarSearch value={query} onChange={setQuery} placeholder="Search schedules…" />
                <FilterMenu
                    title="State"
                    value={stateFilter}
                    onChange={setStateFilter}
                    options={[
                        { value: 'all', label: 'All states' },
                        { value: 'active', label: 'Active' },
                        { value: 'paused', label: 'Paused' },
                    ]}
                />
                {(query || stateFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setQuery('');
                            setStateFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            {schedules.length === 0 ? (
                <ListEmpty
                    icon={Calendar}
                    title="No cron jobs yet"
                    description="Create a scheduled cron job to run automated background tasks for this service."
                    action={createButton}
                />
            ) : visible.length === 0 ? (
                <ListEmpty
                    icon={Search}
                    title="No schedules match your filters"
                    description="Try a different job name, command or cron expression."
                />
            ) : view === 'grid' ? (
                <ViewGrid>
                    {visible.map((job) => (
                        <ViewCard key={job.id} className={job.enabled ? undefined : 'opacity-70'}>
                            <CardHeader icon={<JobTile />} title={job.name}>
                                <CardMenu label={job.name} onDelete={() => deleteSchedule(service.id, job.id)}>
                                    {isScheduleActive(job.last_status) ? (
                                        <DropdownMenuItem
                                            onClick={() => cancelSchedule(job.id)}
                                            className="gap-2 text-xs"
                                        >
                                            <Ban className="size-3.5" /> Cancel run
                                        </DropdownMenuItem>
                                    ) : (
                                        <DropdownMenuItem
                                            onClick={() => runSchedule(service.id, job.id)}
                                            className="gap-2 text-xs"
                                        >
                                            <Play className="size-3.5" /> Run now
                                        </DropdownMenuItem>
                                    )}
                                    <DropdownMenuItem onClick={() => setHistoryId(job.id)} className="gap-2 text-xs">
                                        <History className="size-3.5" /> Run history
                                    </DropdownMenuItem>
                                    <DropdownMenuItem
                                        onClick={() =>
                                            router.patch(
                                                `/services/${service.id}/schedules/${job.id}/enabled`,
                                                { enabled: !job.enabled },
                                                { preserveScroll: true },
                                            )
                                        }
                                        className="gap-2 text-xs"
                                    >
                                        {job.enabled ? <Pause className="size-3.5" /> : <Power className="size-3.5" />}
                                        {job.enabled ? 'Pause job' : 'Resume job'}
                                    </DropdownMenuItem>
                                </CardMenu>
                            </CardHeader>
                            <CardBody>
                                <code className="block truncate rounded-md bg-foreground/[0.04] px-2 py-1 font-mono text-[11px] text-primary">
                                    {job.command}
                                </code>
                            </CardBody>
                            <CardFooter at={job.updated_at ?? job.created_at}>
                                <StatusChip enabled={job.enabled} />
                                <ScheduleChip cron={job.cron_expression} />
                                <TextChip expression={job.service_name ?? 'server host'} />
                            </CardFooter>
                        </ViewCard>
                    ))}
                </ViewGrid>
            ) : (
                <DataTable
                    storageKey="service-schedules"
                    head={
                        <>
                            <Th first>Name</Th>
                            <Th width={160} className="max-md:hidden">
                                Schedule
                            </Th>
                            <Th width={110}>State</Th>
                            <Th align="right" width={140}>
                                Actions
                            </Th>
                        </>
                    }
                    footer={<PaginationFooter pagination={pagination} noun="job" />}
                >
                    {pagination.paged.map((job) => (
                        <Tr key={job.id}>
                            <Td first>
                                <CellTitle
                                    icon={
                                        <CellIcon>
                                            <Calendar className="size-4" />
                                        </CellIcon>
                                    }
                                    title={job.name}
                                    subtitle={job.command}
                                    mono
                                />
                            </Td>
                            <Td mono={!describeCron(job.cron_expression)} muted className="max-md:hidden">
                                <span title={`Cron: ${job.cron_expression} (UTC)`}>
                                    {describeCron(job.cron_expression) ?? job.cron_expression}
                                </span>
                            </Td>
                            <Td>
                                <StatusBadge tone={job.enabled ? 'success' : 'neutral'}>
                                    {job.enabled ? 'Active' : 'Paused'}
                                </StatusBadge>
                            </Td>
                            <Td align="right">
                                <RowActions>{jobActions(job)}</RowActions>
                            </Td>
                        </Tr>
                    ))}
                </DataTable>
            )}

            <ScheduleHistorySheet
                schedule={schedules.find((s) => s.id === historyId) ?? null}
                onClose={() => setHistoryId(null)}
            />
            <ScheduleSheet service={service} schedule={null} open={sheetOpen} onOpenChange={setSheetOpen} />
        </div>
    );
}
