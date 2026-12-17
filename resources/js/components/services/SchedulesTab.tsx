import { RowMenu } from '../ListKit';
import { router } from '@inertiajs/react';
import { Ban, Calendar, CircleDot, History, Pause, Play, Plus, Power, RefreshCw, Search } from 'lucide-react';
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
    useViewMode,
    FilterMenu,
    ClearFilters,
} from '../ListKit';
import { cancelSchedule, isScheduleActive, ScheduleHistorySheet } from '../shared/ScheduleHistorySheet';
import { deleteSchedule, runSchedule, ScheduleSheet } from './ScheduleSheet';
import { ListEmpty } from './SettingsSheet';
import { Button } from '../ui/button';
import { DropdownMenuItem } from '../ui/dropdown';
import { type ScheduleItem, type ServiceDetail } from './types';
import { DataTable, PaginationFooter, Th, Tr, Td, usePagination, CellTitle, CellIcon, StatusBadge } from '../ui/table';
import { allOption, dotOption } from '../shared/OptionIcons';

function StatusChip({ enabled }: { enabled: boolean }) {
    return (
        <span className="flex shrink-0 items-center gap-1.5">
            <span
                aria-hidden
                className={cn('size-1.5 rounded-full', enabled ? 'bg-emerald-500' : 'bg-muted-foreground/40')}
            />
            <span className="font-medium text-foreground">{enabled ? 'Active' : 'Paused'}</span>
        </span>
    );
}

const cronTitle = (job: ScheduleItem) => `Cron: ${job.cron_expression} (${job.timezone ?? 'UTC'})`;
const cronText = (job: ScheduleItem) => describeCron(job.cron_expression, job.timezone ?? 'UTC');

function CardStatus({ enabled, status, output }: { enabled: boolean; status: string | null; output?: string | null }) {
    if (!enabled || !status) {
        return <StatusChip enabled={enabled} />;
    }

    return (
        <span title={output ?? undefined} className="flex min-w-0 shrink-0 items-center gap-1.5">
            <span
                aria-hidden
                className={cn(
                    'size-1.5 rounded-full',
                    status === 'succeeded'
                        ? 'bg-emerald-500'
                        : status === 'failed'
                          ? 'bg-red-500'
                          : 'bg-muted-foreground/40',
                )}
            />
            <span>{status === 'succeeded' ? 'Last run ok' : `Last run ${status}`}</span>
        </span>
    );
}

function LastRun({ status }: { status: string | null }) {
    if (!status) return null;
    const tone = status === 'succeeded' ? 'success' : status === 'failed' ? 'danger' : 'neutral';
    return <StatusBadge tone={tone}>{status === 'succeeded' ? 'Last run ok' : `Last run ${status}`}</StatusBadge>;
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
    const [view, setView] = useViewMode('schedulestab', 'grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<ScheduleItem | null>(null);
    const openEdit = (job: ScheduleItem) => {
        setEditing(job);
        setSheetOpen(true);
    };
    const [historyId, setHistoryId] = useState<number | null>(null);

    const q = query.trim().toLowerCase();
    const visible = useMemo(
        () =>
            schedules.filter(
                (s) =>
                    (stateFilter === 'all' || s.enabled === (stateFilter === 'active')) &&
                    [s.name, s.description, s.command, s.cron_expression, s.timezone, s.service_name]
                        .filter(Boolean)
                        .join(' ')
                        .toLowerCase()
                        .includes(q),
            ),
        [schedules, q, stateFilter],
    );

    const pagination = usePagination(visible, 'service-schedules');

    const jobItems = (job: ScheduleItem) => (
        <>
            {isScheduleActive(job.last_status) ? (
                <DropdownMenuItem onClick={() => cancelSchedule(job.id)} className="gap-2 text-xs">
                    <Ban className="size-3.5" /> Cancel run
                </DropdownMenuItem>
            ) : (
                <DropdownMenuItem onClick={() => runSchedule(service.id, job.id)} className="gap-2 text-xs">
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
        </>
    );

    const createButton = (
        <Button
            type="button"
            onClick={() => {
                setEditing(null);
                setSheetOpen(true);
            }}
            className="h-9 gap-1.5"
        >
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
                        allOption('all', 'All states', CircleDot),
                        dotOption('active', 'Active', 'success'),
                        dotOption('paused', 'Paused', 'muted'),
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
                            <CardHeader
                                icon={<JobTile />}
                                title={job.name}
                                subtitle={<span title={cronTitle(job)}>{cronText(job) ?? job.cron_expression}</span>}
                            >
                                <CardMenu
                                    label={job.name}
                                    onEdit={() => openEdit(job)}
                                    onDelete={() => deleteSchedule(service.id, job.id)}
                                >
                                    {jobItems(job)}
                                </CardMenu>
                            </CardHeader>
                            <CardBody className="overflow-visible">
                                {job.description && <p className="mb-1 truncate text-xs">{job.description}</p>}
                                <span title={job.command} className="block truncate font-mono text-[11px]">
                                    <span className="select-none text-muted-foreground/50">$ </span>
                                    <span className="text-foreground/80">{job.command}</span>
                                </span>
                            </CardBody>
                            <CardFooter at={job.updated_at ?? job.created_at}>
                                <CardStatus enabled={job.enabled} status={job.last_status} output={job.last_output} />
                                <span title="Runs in" className="min-w-0 truncate">
                                    {job.service_name ?? 'server host'}
                                </span>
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
                            <Th align="right" width={64}>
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
                            <Td mono={!cronText(job)} muted className="max-md:hidden">
                                <span title={cronTitle(job)}>{cronText(job) ?? job.cron_expression}</span>
                            </Td>
                            <Td>
                                <StatusBadge tone={job.enabled ? 'success' : 'neutral'}>
                                    {job.enabled ? 'Active' : 'Paused'}
                                </StatusBadge>
                                <LastRun status={job.last_status} />
                            </Td>
                            <Td align="right">
                                <RowMenu
                                    label={job.name}
                                    onEdit={() => openEdit(job)}
                                    onDelete={() => deleteSchedule(service.id, job.id)}
                                >
                                    {jobItems(job)}
                                </RowMenu>
                            </Td>
                        </Tr>
                    ))}
                </DataTable>
            )}

            <ScheduleHistorySheet
                schedule={schedules.find((s) => s.id === historyId) ?? null}
                onClose={() => setHistoryId(null)}
            />
            <ScheduleSheet service={service} schedule={editing} open={sheetOpen} onOpenChange={setSheetOpen} />
        </div>
    );
}
