import { CancelDeploymentButton } from '../components/services/CancelDeploymentButton';
import { Head, Link, router } from '@inertiajs/react';
import { useMemo, useState } from 'react';
import { AppWindow, CircleHelp, Database, Layers, type LucideIcon } from 'lucide-react';
import { DataTable, TableFooter, Td, Th, Tr, usePagination } from '../components/ui/table';
import { deploymentTone, fullDate, formatWhen, TONE_STYLE } from '../lib/deployment-format';
import { ClearFilters, FilterMenu, ListRegion, SectionHeader, Toolbar, ToolbarSearch } from '../components/ListKit';
import { DeploymentLogsSheet } from '../components/services/DeploymentLogsSheet';
import type { DeploymentItem } from '../components/services/types';
import { useDeploymentFallbackPolling } from '../hooks/useDeploymentFallbackPolling';
import { ServiceIcon, type ServiceIconSource } from '../components/shared/ServiceIcon';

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
    useDeploymentFallbackPolling(logsOpen && !!selected && TONE_STYLE[deploymentTone(selected.status)].pulse, [
        'deployments',
    ]);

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
                        { value: 'all', label: 'All statuses' },
                        { value: 'queued', label: 'Queued' },
                        { value: 'running', label: 'Running' },
                        { value: 'succeeded', label: 'Success' },
                        { value: 'failed', label: 'Failed' },
                        { value: 'cancelled', label: 'Cancelled' },
                    ]}
                />
                <FilterMenu
                    title="Service type"
                    value={filters.kind ?? 'all'}
                    onChange={(kind) => applyFilters({ kind: kind === 'all' ? null : kind })}
                    options={[
                        { value: 'all', label: 'All types' },
                        ...Object.entries(SERVICE_TYPES).map(([value, { label, icon: TypeIcon }]) => ({
                            value,
                            label,
                            icon: <TypeIcon className="size-4 shrink-0 text-muted-foreground" />,
                        })),
                    ]}
                />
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
                                <Th first width={320}>
                                    Service
                                </Th>
                                <Th width={160}>Type</Th>
                                <Th width={160}>Status</Th>
                                <Th width={150} align="right">
                                    Last Updated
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

            <DeploymentLogsSheet
                deployment={selected}
                service={selected && (selected.service ?? { kind: 'app', name: `Service #${selected.service_id}` })}
                open={logsOpen}
                onOpenChange={setLogsOpen}
            />
        </>
    );
}
