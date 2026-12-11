import { router } from '@inertiajs/react';
import { HardDrive, Pause, Play, Plus, Power, RefreshCw, RotateCcw, Search, Trash2 } from 'lucide-react';
import { useMemo, useState } from 'react';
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
} from '../ListKit';
import { DropdownMenuItem } from '../ui/dropdown';
import { BackupSheet, deleteBackup, runBackup } from './BackupSheet';
import { ListEmpty } from './SettingsSheet';
import { Button } from '../ui/button';
import { type DestinationItem, type ServiceBackupItem, type ServiceDetail, type ServiceMountItem } from './types';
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

const backupPath = (b: ServiceBackupItem) => `${b.volume_name} → ${b.prefix || 'volume-backups/'}`;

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

function LastRun({ backup }: { backup: ServiceBackupItem }) {
    if (!backup.last_status) {
        return null;
    }
    const tone = backup.last_status === 'succeeded' ? 'success' : 'neutral';

    return (
        <span title={backup.last_output ?? undefined}>
            <StatusBadge tone={tone}>Last run: {backup.last_status}</StatusBadge>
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
    destinations,
    mounts,
}: {
    service: ServiceDetail;
    mounts: ServiceMountItem[];
    backups: ServiceBackupItem[];
    destinations: DestinationItem[];
}) {
    const [query, setQuery] = useState('');
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [sheetOpen, setSheetOpen] = useState(false);

    const q = query.trim().toLowerCase();
    const visible = useMemo(
        () =>
            q
                ? backups.filter((b) =>
                      [b.name, b.volume_name, b.prefix, b.cron_expression]
                          .filter(Boolean)
                          .join(' ')
                          .toLowerCase()
                          .includes(q),
                  )
                : backups,
        [backups, q],
    );

    const pagination = usePagination(visible, 'service-backups');

    const backupActions = (b: ServiceBackupItem) => (
        <>
            <Button
                type="button"
                variant="ghost"
                size="sm"
                title="Run backup now"
                onClick={() => runBackup(b.id)}
                className="h-8 gap-1.5 text-xs text-muted-foreground hover:text-foreground"
            >
                <Play className="size-3.5" /> Run
            </Button>
            <Button
                type="button"
                variant="ghost"
                size="icon"
                title="Restore last backup"
                disabled={!b.last_object_key}
                onClick={() => {
                    if (confirm(`Overwrite "${b.volume_name}" with the last backup?`)) {
                        router.post(`/service-backups/${b.id}/restores`, {}, { preserveScroll: true });
                    }
                }}
                className="size-8 text-muted-foreground hover:text-foreground"
            >
                <RotateCcw className="size-4" />
            </Button>
            <Button
                type="button"
                variant="ghost"
                size="icon"
                title={b.enabled ? 'Pause rule' : 'Resume rule'}
                onClick={() =>
                    router.patch(`/service-backups/${b.id}/enabled`, { enabled: !b.enabled }, { preserveScroll: true })
                }
                className="size-8 text-muted-foreground hover:text-foreground"
            >
                {b.enabled ? <Pause className="size-4" /> : <Power className="size-4" />}
            </Button>
            <Button
                type="button"
                variant="ghost"
                size="icon"
                title="Delete backup rule"
                onClick={() => deleteBackup(b.id)}
                className="size-8 text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
            >
                <Trash2 className="size-4" />
            </Button>
        </>
    );

    const createButton = (
        <Button type="button" onClick={() => setSheetOpen(true)} className="h-9 gap-1.5">
            <Plus className="size-3.5" />
            New Volume Backup
        </Button>
    );

    return (
        <div className="flex min-h-0 w-full flex-1 flex-col gap-5">
            <SectionHeader
                title="Backups"
                description="Scheduled S3 snapshots of this service's volumes."
                action={
                    <>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            onClick={() => router.reload({ only: ['backups'] })}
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
                    title="No volume backups yet"
                    description="Create a volume backup rule to stream S3 snapshots of your container data."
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
                            <CardHeader icon={<BackupTile />} title={b.name}>
                                <CardMenu label={b.name} onDelete={() => deleteBackup(b.id)}>
                                    <DropdownMenuItem onClick={() => runBackup(b.id)} className="gap-2 text-xs">
                                        <Play className="size-3.5" /> Run now
                                    </DropdownMenuItem>
                                    <DropdownMenuItem
                                        disabled={!b.last_object_key}
                                        onClick={() => {
                                            if (confirm(`Overwrite "${b.volume_name}" with the last backup?`)) {
                                                router.post(
                                                    `/service-backups/${b.id}/restores`,
                                                    {},
                                                    { preserveScroll: true },
                                                );
                                            }
                                        }}
                                        className="gap-2 text-xs"
                                    >
                                        <RotateCcw className="size-3.5" /> Restore last backup
                                    </DropdownMenuItem>
                                    <DropdownMenuItem
                                        onClick={() =>
                                            router.patch(
                                                `/service-backups/${b.id}/enabled`,
                                                { enabled: !b.enabled },
                                                { preserveScroll: true },
                                            )
                                        }
                                        className="gap-2 text-xs"
                                    >
                                        {b.enabled ? <Pause className="size-3.5" /> : <Power className="size-3.5" />}
                                        {b.enabled ? 'Pause rule' : 'Resume rule'}
                                    </DropdownMenuItem>
                                </CardMenu>
                            </CardHeader>
                            <CardBody>
                                <code className="block truncate rounded-md bg-foreground/[0.04] px-2 py-1 font-mono text-[11px] text-primary">
                                    {backupPath(b)}
                                </code>
                            </CardBody>
                            <CardFooter at={b.updated_at ?? b.created_at}>
                                <StatusChip enabled={b.enabled} />
                                <ScheduleChip cron={b.cron_expression} />
                                <LastRun backup={b} />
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
                            <Th className="max-md:hidden">Volume → prefix</Th>
                            <Th width={140} className="max-lg:hidden">
                                Schedule
                            </Th>
                            <Th width={110}>State</Th>
                            <Th align="right" width={140}>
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
                                <RowActions>{backupActions(b)}</RowActions>
                            </Td>
                        </Tr>
                    ))}
                </DataTable>
            )}

            <BackupSheet
                service={service}
                mounts={mounts}
                destinations={destinations}
                backup={null}
                open={sheetOpen}
                onOpenChange={setSheetOpen}
            />
        </div>
    );
}
