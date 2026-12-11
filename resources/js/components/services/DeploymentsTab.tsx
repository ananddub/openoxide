import { RowMenu } from '../ListKit';
import { DropdownMenuItem } from '../ui/dropdown';
import { router } from '@inertiajs/react';
import { Activity, History, Loader2, RefreshCw, Search, Trash2, Zap } from 'lucide-react';
import { useState } from 'react';
import { deploymentTone, formatDuration, formatWhen, fullDate, TONE_STYLE } from '../../lib/deployment-format';
import { cn } from '../../lib/utils';
import { ClearFilters, ConfirmDialog, FilterMenu, SectionHeader, Toolbar, ToolbarSearch } from '../ListKit';
import { ListEmpty } from './SettingsSheet';
import { Button } from '../ui/button';
import { DataTable, TableFooter, Td, Th, Tr, usePagination } from '../ui/table';
import { DeploymentLogsSheet } from './DeploymentLogsSheet';
import { CancelDeploymentButton } from './CancelDeploymentButton';
import type { DeploymentItem, ServiceDetail } from './types';

export function DeploymentsTab({
    service,
    deployments,
    activeDeployment,
    isDeploying,
    onDeploy,
}: {
    service: ServiceDetail;
    deployments: DeploymentItem[];
    activeDeployment?: DeploymentItem;
    isDeploying: boolean;
    onDeploy: () => void;
}) {
    const [selectedId, setSelectedId] = useState<number | null>(null);
    const [logsOpen, setLogsOpen] = useState(false);
    const [busy, setBusy] = useState<string | null>(null);
    const [statusFilter, setStatusFilter] = useState('all');
    const [search, setSearch] = useState('');
    const [rollbackTarget, setRollbackTarget] = useState<DeploymentItem | null>(null);

    // Newest first, so the first success is what the service runs now.
    const currentId = deployments.find((d) => d.status === 'succeeded')?.id;
    const canRollBack = (d: DeploymentItem) =>
        service.kind !== 'database' && d.status === 'succeeded' && d.rollbackable && d.id !== currentId;

    const rollBack = () => {
        if (!rollbackTarget) return;
        const id = rollbackTarget.id;
        setRollbackTarget(null);
        setBusy('rollback');
        router.post(`/deployments/${id}/rollbacks`, {}, { preserveScroll: true, onFinish: () => setBusy(null) });
    };

    const q = search.trim().toLowerCase().replace(/^#/, '');
    const visible = deployments.filter(
        (d) =>
            (statusFilter === 'all' || deploymentTone(d.status) === statusFilter) &&
            (String(d.id).includes(q) || (d.commit_sha ?? '').toLowerCase().includes(q)),
    );
    const pagination = usePagination(visible, 'service-deployments');

    const isProcessing = busy !== null;

    const openLogs = (id: number) => {
        setSelectedId(id);
        setLogsOpen(true);
    };

    const clearHistory = () => {
        if (!confirm('Clear deployment history? Past build logs are deleted.')) return;
        setBusy('clear');
        router.delete(`/services/${service.id}/deployments`, {
            preserveScroll: true,
            onFinish: () => setBusy(null),
        });
    };

    const pill = (isDeploying || isProcessing) && (
        <CancelDeploymentButton
            key={activeDeployment?.id}
            id={isProcessing ? null : activeDeployment?.id}
            className="rounded-md bg-foreground/[0.05] px-2 py-1 text-xs font-medium text-muted-foreground"
        >
            <Activity className="size-3.5 animate-spin" />
            {isProcessing ? 'Triggering...' : 'Active Build'}
        </CancelDeploymentButton>
    );

    const kindDesc =
        service.kind === 'compose' ? 'compose stack' : service.kind === 'database' ? 'database' : 'application';

    return (
        <div className={'flex min-h-0 w-full flex-1 flex-col gap-4'}>
            <SectionHeader
                title="Deployment logs"
                description={`Build, deploy and lifecycle events for this ${kindDesc}.`}
                action={
                    <>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            onClick={clearHistory}
                            disabled={isProcessing || deployments.length === 0}
                            title="Clear history"
                            className="size-9 text-muted-foreground hover:bg-destructive/10 hover:text-destructive"
                        >
                            <Trash2 className="size-4" />
                        </Button>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            onClick={() => router.reload({ only: ['deployments'] })}
                            disabled={isProcessing}
                            title="Refresh"
                            className="size-9 text-muted-foreground hover:text-foreground"
                        >
                            <RefreshCw className={cn('size-4', busy === 'refresh' && 'animate-spin')} />
                        </Button>
                        {isDeploying && activeDeployment ? (
                            <CancelDeploymentButton
                                key={activeDeployment.id}
                                id={activeDeployment.id}
                                className="h-9 rounded-lg bg-primary px-3 text-sm font-medium text-primary-foreground hover:bg-destructive hover:text-white focus-visible:bg-destructive focus-visible:text-white"
                            >
                                <Loader2 className="size-3.5 animate-spin" />
                                Deploying...
                            </CancelDeploymentButton>
                        ) : (
                            <Button
                                type="button"
                                onClick={onDeploy}
                                disabled={isDeploying || isProcessing}
                                aria-busy={isDeploying}
                                className="h-9 gap-1.5"
                            >
                                {isDeploying ? (
                                    <Loader2 className="size-3.5 animate-spin" />
                                ) : (
                                    <Zap className="size-3.5" />
                                )}
                                {isDeploying ? 'Deploying...' : deployments.length > 0 ? 'Redeploy' : 'Deploy'}
                            </Button>
                        )}
                    </>
                }
            >
                {pill}
            </SectionHeader>

            <Toolbar>
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search by ID or commit…" />
                <FilterMenu
                    title="Status"
                    value={statusFilter}
                    onChange={setStatusFilter}
                    options={[
                        { value: 'all', label: 'All statuses' },
                        ...Object.entries(TONE_STYLE).map(([value, tone]) => ({
                            value,
                            label: tone.label,
                        })),
                    ]}
                />
                {(search || statusFilter !== 'all') && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setStatusFilter('all');
                        }}
                    />
                )}
            </Toolbar>

            {deployments.length === 0 ? (
                <ListEmpty icon={Zap} title="No deployments yet" description="Trigger a deploy to start the history." />
            ) : visible.length === 0 ? (
                <ListEmpty
                    icon={Search}
                    title="No deployments match your filters"
                    description="Try another status, ID or commit."
                />
            ) : (
                <DataTable
                    storageKey="service-deployments"
                    head={
                        <>
                            <Th first width={150}>
                                Deployment
                            </Th>
                            <Th width={130}>Status</Th>
                            <Th width={110}>Commit</Th>
                            <Th width={110}>Duration</Th>
                            <Th width={150} align="right">
                                When
                            </Th>
                            <Th width={64} align="right">
                                Actions
                            </Th>
                        </>
                    }
                    footer={
                        <TableFooter
                            page={pagination.page}
                            pageSize={pagination.pageSize}
                            total={pagination.total}
                            totalPages={pagination.totalPages}
                            onPageChange={pagination.setPage}
                            onPageSizeChange={pagination.setPageSize}
                            itemLabel={pagination.total === 1 ? 'deployment' : 'deployments'}
                        />
                    }
                >
                    {pagination.paged.map((d) => {
                        const tone = TONE_STYLE[deploymentTone(d.status)];
                        return (
                            <Tr key={d.id} onClick={() => openLogs(d.id)}>
                                <Td first>
                                    <button
                                        type="button"
                                        aria-label={`View logs for deployment #${d.id}`}
                                        className="cursor-pointer rounded-sm font-medium focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-ring"
                                    >
                                        Deployment #{d.id}
                                    </button>
                                    {d.rollback_of_id && (
                                        <span className="ml-1.5 text-[11px] text-muted-foreground">
                                            rollback to #{d.rollback_of_id}
                                        </span>
                                    )}
                                </Td>
                                <Td>
                                    <span
                                        aria-hidden
                                        className={cn(
                                            'size-2 shrink-0 rounded-full',
                                            tone.dot,
                                            tone.pulse && 'animate-pulse',
                                        )}
                                    />
                                    <span className="truncate">{tone.label}</span>
                                </Td>
                                <Td mono muted>
                                    {d.commit_sha ? d.commit_sha.slice(0, 7) : '—'}
                                </Td>
                                <Td muted>{formatDuration(d.started_at, d.finished_at)}</Td>
                                <Td align="right" muted>
                                    <span title={fullDate(d.created_at)}>{formatWhen(d.created_at)}</span>
                                </Td>
                                <Td align="right">
                                    {canRollBack(d) ? (
                                        <RowMenu label={`Deployment #${d.id}`}>
                                            <DropdownMenuItem
                                                disabled={isDeploying || isProcessing}
                                                onClick={() => setRollbackTarget(d)}
                                                className="gap-2 text-xs"
                                            >
                                                <History className="size-3.5" /> Roll back to this deployment
                                            </DropdownMenuItem>
                                        </RowMenu>
                                    ) : d.id === currentId ? (
                                        <span className="text-[11px] text-muted-foreground">Current</span>
                                    ) : null}
                                </Td>
                            </Tr>
                        );
                    })}
                </DataTable>
            )}

            <ConfirmDialog
                open={!!rollbackTarget}
                onClose={() => setRollbackTarget(null)}
                onConfirm={rollBack}
                title={`Roll back to deployment #${rollbackTarget?.id}?`}
                description={
                    service.kind === 'compose'
                        ? 'Redeploys the compose file or commit that deployment used. Variables and settings stay as they are now, and data in volumes is not reverted.'
                        : 'Restarts the image that deployment ran. Variables and settings stay as they are now, and data is not reverted.'
                }
                confirmLabel="Roll back"
            />

            <DeploymentLogsSheet
                deployment={deployments.find((d) => d.id === selectedId)}
                service={service}
                open={logsOpen}
                onOpenChange={setLogsOpen}
            />
        </div>
    );
}
