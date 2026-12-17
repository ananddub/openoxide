import { RowMenu } from '../ListKit';
import { router } from '@inertiajs/react';
import {
    ArrowRight,
    FileText,
    HardDrive,
    History,
    Pause,
    Play,
    Plus,
    Power,
    RefreshCw,
    RotateCcw,
    Search,
} from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { describeCron } from '../../lib/cron';
import { cn } from '../../lib/utils';
import {
    CardMenu,
    RowTile,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    ViewCard,
    CardHeader,
    CardBody,
    CardFooter,
    ViewGrid,
    ViewToggle,
    useViewMode,
} from '../ListKit';
import { DropdownMenuItem } from '../ui/dropdown';
import { BackupHistorySheet } from './BackupHistorySheet';
import { BackupLogSheet } from './BackupLogSheet';
import { BackupSheet, deleteBackup, runBackup } from './BackupSheet';
import { RestoreSheet, type RestoreTarget } from './RestoreSheet';
import { ListEmpty } from './SettingsSheet';
import { Button } from '../ui/button';
import {
    type DestinationItem,
    type ServiceBackupItem,
    type ServiceBackupRunItem,
    type ServiceDetail,
    type ServiceMountItem,
} from './types';
import { DataTable, PaginationFooter, Th, Tr, Td, usePagination, CellTitle, CellIcon, StatusBadge } from '../ui/table';

const sourceLabel = (b: ServiceBackupItem) =>
    b.compose_service ? `${b.compose_service} (${b.db_type})` : b.volume_name;

const prefixLabel = (b: ServiceBackupItem) => b.prefix || (b.compose_service ? 'database-backups/' : 'volume-backups/');

const destinationLabel = (b: ServiceBackupItem, destinations: DestinationItem[]) => {
    const dest = destinations.find((d) => d.id === b.destination_id);
    const prefix = prefixLabel(b);

    return dest ? `${dest.name} / ${prefix}` : prefix;
};

const backupPath = (b: ServiceBackupItem) => `${sourceLabel(b)} → ${prefixLabel(b)}`;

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

function LastRun({ backup }: { backup: ServiceBackupItem }) {
    if (!backup.last_status) {
        return null;
    }
    const tone = backup.last_status === 'succeeded' ? 'success' : 'neutral';

    return (
        <span title={backup.last_output ?? undefined}>
            <StatusBadge tone={tone}>
                {backup.last_status === 'succeeded' ? 'Last run ok' : `Last run ${backup.last_status}`}
            </StatusBadge>
        </span>
    );
}

function BackupTile() {
    return (
        <RowTile>
            <HardDrive className="size-4" />
        </RowTile>
    );
}

export function BackupsTab({
    service,
    backups,
    runs,
    destinations,
    mounts,
}: {
    service: ServiceDetail;
    mounts: ServiceMountItem[];
    backups: ServiceBackupItem[];
    runs: ServiceBackupRunItem[];
    destinations: DestinationItem[];
}) {
    const [query, setQuery] = useState('');
    const [view, setView] = useViewMode('backupstab', 'grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<ServiceBackupItem | null>(null);
    const [historyOf, setHistoryOf] = useState<ServiceBackupItem | null>(null);
    const [restoring, setRestoring] = useState<RestoreTarget | null>(null);
    const [logId, setLogId] = useState<number | null>(null);
    const running = backups.some((b) => b.last_status === 'queued' || b.last_status === 'running');
    useEffect(() => {
        if (!running) return;
        const timer = window.setInterval(() => router.reload({ only: ['backups', 'backupRuns'] }), 3000);
        return () => window.clearInterval(timer);
    }, [running]);
    const openEdit = (b: ServiceBackupItem) => {
        setEditing(b);
        setSheetOpen(true);
    };

    const q = query.trim().toLowerCase();
    const visible = useMemo(
        () =>
            q
                ? backups.filter((b) =>
                      [b.name, b.volume_name, b.compose_service, b.prefix, b.cron_expression]
                          .filter(Boolean)
                          .join(' ')
                          .toLowerCase()
                          .includes(q),
                  )
                : backups,
        [backups, q],
    );

    const pagination = usePagination(visible, 'service-backups');

    const backupItems = (b: ServiceBackupItem) => (
        <>
            <DropdownMenuItem onClick={() => runBackup(b.id)} className="gap-2 text-xs">
                <Play className="size-3.5" /> Run now
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setRestoring({ backup: b })} className="gap-2 text-xs">
                <RotateCcw className="size-3.5" /> Restore…
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setHistoryOf(b)} className="gap-2 text-xs">
                <History className="size-3.5" /> Run history
            </DropdownMenuItem>
            <DropdownMenuItem onClick={() => setLogId(b.id)} className="gap-2 text-xs">
                <FileText className="size-3.5" /> Last run log
            </DropdownMenuItem>
            <DropdownMenuItem
                onClick={() =>
                    router.patch(`/service-backups/${b.id}/enabled`, { enabled: !b.enabled }, { preserveScroll: true })
                }
                className="gap-2 text-xs"
            >
                {b.enabled ? <Pause className="size-3.5" /> : <Power className="size-3.5" />}
                {b.enabled ? 'Pause rule' : 'Resume rule'}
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
            <Plus className="size-3.5" />
            New Backup
        </Button>
    );

    return (
        <div className="flex min-h-0 w-full flex-1 flex-col gap-5">
            <SectionHeader
                title="Backups"
                description="Scheduled S3 backups of this service's volumes and databases."
                action={
                    <>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            onClick={() => router.reload({ only: ['backups', 'backupRuns'] })}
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
                <ToolbarSearch value={query} onChange={setQuery} placeholder="Search backup rules…" />
            </Toolbar>

            {backups.length === 0 ? (
                <ListEmpty
                    icon={HardDrive}
                    title="No backups yet"
                    description="Create a backup rule to stream your container data or database to S3."
                    action={createButton}
                />
            ) : visible.length === 0 ? (
                <ListEmpty
                    icon={Search}
                    title="No backup rules match your search"
                    description="Try a different name, volume, prefix or cron expression."
                />
            ) : view === 'grid' ? (
                <ViewGrid>
                    {visible.map((b) => (
                        <ViewCard key={b.id} className={b.enabled ? undefined : 'opacity-70'}>
                            <CardHeader
                                icon={<BackupTile />}
                                title={b.name}
                                subtitle={
                                    <span title={`Cron: ${b.cron_expression} (UTC)`}>
                                        {describeCron(b.cron_expression) ?? b.cron_expression}
                                    </span>
                                }
                            >
                                <CardMenu label={b.name} onEdit={() => openEdit(b)} onDelete={() => deleteBackup(b.id)}>
                                    {backupItems(b)}
                                </CardMenu>
                            </CardHeader>
                            <CardBody className="overflow-visible">
                                <div className="flex min-w-0 items-center gap-2 text-xs">
                                    <span title={sourceLabel(b)} className="min-w-0 truncate font-mono text-foreground">
                                        {sourceLabel(b)}
                                    </span>
                                    <ArrowRight className="size-3 shrink-0 text-muted-foreground/60" />
                                    <span
                                        title={destinationLabel(b, destinations)}
                                        className="min-w-0 truncate text-muted-foreground"
                                    >
                                        {destinationLabel(b, destinations)}
                                    </span>
                                </div>
                            </CardBody>
                            <CardFooter at={b.updated_at ?? b.created_at}>
                                <CardStatus enabled={b.enabled} status={b.last_status} output={b.last_output} />
                            </CardFooter>
                        </ViewCard>
                    ))}
                </ViewGrid>
            ) : (
                <DataTable
                    storageKey="service-backups"
                    head={
                        <>
                            <Th first>Name</Th>
                            <Th className="max-md:hidden">Source → prefix</Th>
                            <Th width={140} className="max-lg:hidden">
                                Schedule
                            </Th>
                            <Th width={110}>State</Th>
                            <Th align="right" width={64}>
                                Actions
                            </Th>
                        </>
                    }
                    footer={<PaginationFooter pagination={pagination} noun="backup rule" />}
                >
                    {pagination.paged.map((b) => (
                        <Tr key={b.id}>
                            <Td first>
                                <CellTitle
                                    icon={
                                        <CellIcon>
                                            <HardDrive className="size-4" />
                                        </CellIcon>
                                    }
                                    title={b.name}
                                />
                            </Td>
                            <Td mono muted className="max-md:hidden">
                                {backupPath(b)}
                            </Td>
                            <Td mono={!describeCron(b.cron_expression)} muted className="max-lg:hidden">
                                <span title={`Cron: ${b.cron_expression} (UTC)`}>
                                    {describeCron(b.cron_expression) ?? b.cron_expression}
                                </span>
                            </Td>
                            <Td>
                                <StatusBadge tone={b.enabled ? 'success' : 'neutral'}>
                                    {b.enabled ? 'Active' : 'Paused'}
                                </StatusBadge>
                                <LastRun backup={b} />
                            </Td>
                            <Td align="right">
                                <RowMenu label={b.name} onEdit={() => openEdit(b)} onDelete={() => deleteBackup(b.id)}>
                                    {backupItems(b)}
                                </RowMenu>
                            </Td>
                        </Tr>
                    ))}
                </DataTable>
            )}

            <BackupHistorySheet
                backup={historyOf}
                runs={runs}
                onRestore={(run) => {
                    if (historyOf) setRestoring({ backup: historyOf, run });
                    setHistoryOf(null);
                }}
                onClose={() => setHistoryOf(null)}
            />
            <RestoreSheet
                target={restoring}
                service={service}
                mounts={mounts}
                destinations={destinations}
                backups={backups}
                runs={runs}
                onClose={() => setRestoring(null)}
            />
            <BackupLogSheet backup={backups.find((b) => b.id === logId) ?? null} onClose={() => setLogId(null)} />

            <BackupSheet
                service={service}
                mounts={mounts}
                destinations={destinations}
                backup={editing}
                open={sheetOpen}
                onOpenChange={setSheetOpen}
            />
        </div>
    );
}
