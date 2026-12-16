import { CancelDeploymentButton } from '../components/services/CancelDeploymentButton';
import { Head, Link, router } from '@inertiajs/react';
import { useEffect, useMemo, useState } from 'react';
import { AppWindow, Ban, CircleHelp, Database, Layers, type LucideIcon, Trash2 } from 'lucide-react';
import { DataTable, TableFooter, Td, Th, Tr, usePagination } from '../components/ui/table';
import { deploymentTone, fullDate, formatWhen, TONE_STYLE } from '../lib/deployment-format';
import {
    ClearFilters,
    ConfirmDialog,
    FilterMenu,
    ListRegion,
    RowMenu,
    SectionHeader,
    Toolbar,
    ToolbarButton,
    ToolbarSearch,
} from '../components/ListKit';
import { Checkbox } from '../components/ui/checkbox';
import { DropdownMenuItem } from '../components/ui/dropdown';
import { DeploymentLogsSheet } from '../components/services/DeploymentLogsSheet';
import type { DeploymentItem } from '../components/services/types';
import { ServiceIcon, type ServiceIconSource } from '../components/shared/ServiceIcon';
import { allOption, allStatusesOption, deploymentToneOption } from '../components/shared/OptionIcons';

interface Deployment extends DeploymentItem {
    service?: (ServiceIconSource & { id: number; name: string }) | null;
    updated_at: string;
}

const SERVICE_TYPES: Record<ServiceIconSource['kind'], { label: string; icon: LucideIcon }> = {
    app: { label: 'Application', icon: AppWindow },
    database: { label: 'Database', icon: Database },
    compose: { label: 'Compose Stack', icon: Layers },
};

interface Filters {
    status: string | null;
    kind: string | null;
}

function historyUrl(filters: Filters, pageToken?: string): string {
    const query = new URLSearchParams();
    for (const [key, value] of Object.entries({ ...filters, page_token: pageToken })) {
        if (value) query.set(key, value);
    }
    return query.size ? `/deployments?${query}` : '/deployments';
}

function Status({ id, status }: { id: number; status: string }) {
    const tone = TONE_STYLE[deploymentTone(status)];
    const content = (
        <>
            <span
                aria-hidden
                className={`size-2 shrink-0 rounded-full ${tone.dot} ${tone.pulse ? 'animate-pulse' : ''}`}
            />
            <span className="truncate">{tone.label}</span>
        </>
    );
    return tone.pulse ? (
        <CancelDeploymentButton id={id} className="-ml-2 gap-2 px-2 py-0.5">
            {content}
        </CancelDeploymentButton>
    ) : (
        <span className="flex items-center gap-2">{content}</span>
    );
}

function ServiceType({ kind }: { kind?: ServiceIconSource['kind'] }) {
    const { label, icon: Icon } = kind ? SERVICE_TYPES[kind] : { label: 'Unknown', icon: CircleHelp };
    return (
        <span className="flex items-center gap-2 text-muted-foreground">
            <Icon aria-hidden className="size-3.5 shrink-0" />
            <span className="truncate">{label}</span>
        </span>
    );
}

export default function Deployments({
    deployments,
    nextPageToken,
    isFirstPage,
    filters,
}: {
    deployments: Deployment[];
    nextPageToken: string | null;
    isFirstPage: boolean;
    filters: Filters;
}) {
    const [search, setSearch] = useState('');
    const [selectedId, setSelectedId] = useState<number | null>(null);
    const [logsOpen, setLogsOpen] = useState(false);
    const selected = deployments.find((d) => d.id === selectedId);
    const [checked, setChecked] = useState<number[]>([]);
    const [deleteTarget, setDeleteTarget] = useState<Deployment | null>(null);
    const [bulkDelete, setBulkDelete] = useState(false);

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        if (!q) return deployments;
        return deployments.filter(
            (d) =>
                (d.service?.name ?? '').toLowerCase().includes(q) ||
                d.status.toLowerCase().includes(q) ||
                String(d.id).includes(q),
        );
    }, [deployments, search]);

    const pagination = usePagination(filtered, 'deployments');
    const isFiltered = !!(filters.status || filters.kind);
    const isActive = (d: Deployment) => d.status === 'queued' || d.status === 'running';

    const pageIds = pagination.paged.map((d) => d.id);
    const allChecked = pageIds.length > 0 && pageIds.every((id) => checked.includes(id));
    // Ids that vanished from the list (deleted elsewhere) are not counted.
    const chosen = deployments.filter((d) => checked.includes(d.id));
    const chosenActive = chosen.filter(isActive).length;

    useEffect(
        () => setChecked([]),
        [pagination.page, pagination.pageSize, search, filters.status, filters.kind, nextPageToken, isFirstPage],
    );

    const options = (onFinish: () => void) => ({
        preserveScroll: true,
        preserveState: true,
        onSuccess: () => setChecked([]),
        onFinish,
    });
    const deleteOne = () =>
        deleteTarget &&
        router.delete(
            `/deployments/${deleteTarget.id}${isActive(deleteTarget) ? '?force=true' : ''}`,
            options(() => setDeleteTarget(null)),
        );
    const deleteChosen = () =>
        router.delete(`/deployments${chosenActive > 0 ? '?force=true' : ''}`, {
            data: { ids: chosen.map((d) => d.id) },
            ...options(() => setBulkDelete(false)),
        });

    const applyFilters = (next: Partial<Filters>) => {
        pagination.setPage(1);
        router.get(historyUrl({ ...filters, ...next }), {}, { preserveState: true, replace: true });
    };

    return (
        <>
            <Head title="Deployments" />
            <SectionHeader
                title="Deployments"
                description="Long-running SSH deployment operations across all services."
            />

            <Toolbar>
                <ToolbarSearch
                    value={search}
                    onChange={setSearch}
                    placeholder="Search deployments by service, status, or ID..."
                />
                <FilterMenu
                    title="Status"
                    value={filters.status ?? 'all'}
                    onChange={(status) => applyFilters({ status: status === 'all' ? null : status })}
                    options={[
                        allStatusesOption(),
                        deploymentToneOption('queued', 'queued'),
                        deploymentToneOption('running', 'running'),
                        deploymentToneOption('succeeded', 'success'),
                        deploymentToneOption('failed', 'failed'),
                        deploymentToneOption('cancelled', 'cancelled'),
                    ]}
                />
                <FilterMenu
                    title="Service type"
                    value={filters.kind ?? 'all'}
                    onChange={(kind) => applyFilters({ kind: kind === 'all' ? null : kind })}
                    options={[
                        allOption('all', 'All types', Layers),
                        ...Object.entries(SERVICE_TYPES).map(([value, { label, icon: TypeIcon }]) => ({
                            value,
                            label,
                            icon: <TypeIcon className="size-4 shrink-0 text-muted-foreground" />,
                        })),
                    ]}
                />
                {chosen.length > 0 && (
                    <ToolbarButton
                        icon={Trash2}
                        label={chosen.length}
                        tone="destructive"
                        title={`Delete ${chosen.length} selected`}
                        aria-label={`Delete ${chosen.length} selected`}
                        onClick={() => setBulkDelete(true)}
                    />
                )}
                {(search || isFiltered) && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            if (isFiltered) applyFilters({ status: null, kind: null });
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-border p-12 text-center text-sm text-muted-foreground">
                        {deployments.length === 0 && !isFiltered
                            ? 'No deployments yet. Open a project and click Deploy on any service.'
                            : 'No deployments match your filters.'}
                    </div>
                ) : (
                    <DataTable
                        storageKey="deployments-by-service"
                        head={
                            <>
                                <Th first width={56} minWidth={56}>
                                    <Checkbox
                                        aria-label="Select all deployments on this page"
                                        checked={allChecked}
                                        onCheckedChange={(on) => setChecked(on ? pageIds : [])}
                                    />
                                </Th>
                                <Th width={320}>Service</Th>
                                <Th width={160}>Type</Th>
                                <Th width={160}>Status</Th>
                                <Th width={150} align="right">
                                    Last Updated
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
                        {pagination.paged.map((d) => (
                            <Tr
                                key={d.id}
                                onClick={() => {
                                    setSelectedId(d.id);
                                    setLogsOpen(true);
                                }}
                            >
                                <Td first>
                                    <span onClick={(event) => event.stopPropagation()} className="inline-flex">
                                        <Checkbox
                                            aria-label={`Select deployment #${d.id}`}
                                            checked={checked.includes(d.id)}
                                            onCheckedChange={(on) =>
                                                setChecked(
                                                    on ? [...checked, d.id] : checked.filter((id) => id !== d.id),
                                                )
                                            }
                                        />
                                    </span>
                                </Td>
                                <Td>
                                    {/* No handler: the button's click, including Enter and Space, bubbles to the row. */}
                                    <button
                                        type="button"
                                        className="flex cursor-pointer items-center gap-2 rounded-sm text-left focus-visible:outline-2 focus-visible:outline-ring"
                                    >
                                        <ServiceIcon service={d.service ?? { kind: 'app' }} className="size-4" />
                                        <span className="truncate font-medium">
                                            {d.service?.name ?? `Service #${d.service_id}`}
                                        </span>
                                    </button>
                                </Td>
                                <Td>
                                    <ServiceType kind={d.service?.kind} />
                                </Td>
                                <Td>
                                    <Status id={d.id} status={d.status} />
                                </Td>
                                <Td align="right" muted>
                                    <span title={fullDate(d.updated_at)}>{formatWhen(d.updated_at)}</span>
                                </Td>
                                <Td align="right">
                                    <RowMenu label={`Deployment #${d.id}`} onDelete={() => setDeleteTarget(d)}>
                                        {isActive(d) && (
                                            <DropdownMenuItem
                                                className="gap-2 text-xs"
                                                onClick={() =>
                                                    router.post(
                                                        `/deployments/${d.id}/cancel`,
                                                        {},
                                                        { preserveScroll: true, preserveState: true },
                                                    )
                                                }
                                            >
                                                <Ban className="size-3.5" /> Cancel deployment
                                            </DropdownMenuItem>
                                        )}
                                    </RowMenu>
                                </Td>
                            </Tr>
                        ))}
                    </DataTable>
                )}
                {(!isFirstPage || nextPageToken) && (
                    <div className="mt-3 flex justify-end gap-4 text-xs font-medium text-muted-foreground">
                        {!isFirstPage && (
                            <Link href={historyUrl(filters)} className="hover:text-foreground">
                                Newest
                            </Link>
                        )}
                        {nextPageToken && (
                            <Link href={historyUrl(filters, nextPageToken)} className="hover:text-foreground">
                                Older deployments
                            </Link>
                        )}
                    </div>
                )}
            </ListRegion>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                title={`Delete Deployment #${deleteTarget?.id ?? ''}`}
                description={
                    deleteTarget && isActive(deleteTarget)
                        ? 'This deployment is still running. It will be cancelled, then deleted along with its logs.'
                        : 'Its build logs are deleted too. This cannot be undone.'
                }
                confirmLabel="Delete"
                onConfirm={deleteOne}
            />

            <ConfirmDialog
                open={bulkDelete}
                onClose={() => setBulkDelete(false)}
                title="Delete Deployments"
                description={`Delete ${chosen.length} deployments and their logs?${chosenActive > 0 ? ` ${chosenActive} still active will be cancelled first.` : ''} This cannot be undone.`}
                confirmLabel="Delete"
                onConfirm={deleteChosen}
            />

            <DeploymentLogsSheet
                deployment={selected}
                service={selected && (selected.service ?? { kind: 'app', name: `Service #${selected.service_id}` })}
                open={logsOpen}
                onOpenChange={setLogsOpen}
            />
        </>
    );
}
