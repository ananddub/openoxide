import { RowMenu } from '../components/ListKit';
import { DropdownMenuItem } from '../components/ui/dropdown';
import { Head, router } from '@inertiajs/react';
import { Copy, Globe, RefreshCw, TriangleAlert } from 'lucide-react';
import { useEffect, useState } from 'react';
import { ListRegion, SectionHeader, Toolbar, ToolbarSearch } from '../components/ListKit';
import { type DnsProvider, type DnsZone, providerLabel } from '../components/shared/dns';
import { FormErrors } from '../components/shared/FormErrors';
import { Button } from '../components/ui/button';
import {
    CellIcon,
    CellTitle,
    DataTable,
    PaginationFooter,
    TableEmpty,
    Td,
    Th,
    Tr,
    usePagination,
} from '../components/ui/table';
import { setPageContext } from '../lib/pageContextNav';
import { copyText } from '../lib/clipboard';

export default function DnsZones({
    provider,
    zones,
    sync_error: syncError,
}: {
    provider: DnsProvider;
    zones: DnsZone[];
    sync_error: string | null;
}) {
    const [search, setSearch] = useState('');
    const [syncing, setSyncing] = useState(false);
    const query = search.trim().toLowerCase();
    const filtered = zones.filter((z) => `${z.name} ${z.zone_id}`.toLowerCase().includes(query));
    const pagination = usePagination(filtered, 'dns-zones');

    useEffect(() => {
        setPageContext({
            breadcrumbs: [{ label: 'DNS Providers', href: '/dns-providers' }, { label: provider.name }],
        });
        return () => setPageContext(null);
    }, [provider.name]);

    const sync = () =>
        router.post(
            `/dns-providers/${provider.id}/sync`,
            {},
            {
                preserveScroll: true,
                onStart: () => setSyncing(true),
                onFinish: () => setSyncing(false),
            },
        );

    return (
        <>
            <Head title={`${provider.name} zones`} />
            <SectionHeader
                title={provider.name}
                description={`Zones in this ${providerLabel(provider.provider_type)} account.`}
                action={
                    <Button onClick={sync} disabled={syncing} className="h-9 gap-1.5">
                        <RefreshCw className={`size-3.5 ${syncing ? 'animate-spin' : ''}`} />
                        Sync Zones
                    </Button>
                }
            />

            {provider.last_test_status === 'failed' && (
                <div
                    role="alert"
                    className="mb-3 flex gap-2.5 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2.5 text-xs text-destructive"
                >
                    <TriangleAlert className="size-4 shrink-0" />
                    <div>
                        <p className="font-medium">Can't reach this provider</p>
                        <p className="mt-0.5">
                            The last sync or connection test failed, so these zones may be out of date. Check the
                            credentials, then sync again.
                        </p>
                    </div>
                </div>
            )}
            {syncError && <FormErrors errors={{ sync: `Zone sync failed. ${syncError}` }} />}

            <Toolbar>
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search Zones" />
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <TableEmpty
                        icon={<Globe className="size-8" />}
                        title={zones.length === 0 ? 'No zones yet' : 'No matching zones'}
                        hint={zones.length === 0 ? 'Sync to load the zones from your provider.' : undefined}
                    />
                ) : (
                    <DataTable
                        storageKey="dns-zones"
                        head={
                            <>
                                <Th first>Zone</Th>
                                <Th width={120}>Records</Th>
                                <Th width={220} className="max-md:hidden">
                                    Last Synced
                                </Th>
                                <Th align="right" width={64}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="zone" />}
                    >
                        {pagination.paged.map((zone) => (
                            <Tr key={zone.id} onClick={() => router.visit(`/dns-zones/${zone.id}`)}>
                                <Td first>
                                    <CellTitle
                                        icon={
                                            <CellIcon>
                                                <Globe className="size-4" />
                                            </CellIcon>
                                        }
                                        title={zone.name}
                                        subtitle={zone.zone_id}
                                        mono
                                    />
                                </Td>
                                <Td muted>{zone.records_count ?? 0}</Td>
                                <Td muted className="max-md:hidden">
                                    {zone.last_synced_at ? new Date(zone.last_synced_at).toLocaleString() : 'Never'}
                                </Td>
                                <Td align="right">
                                    <RowMenu label={zone.name}>
                                        <DropdownMenuItem
                                            onClick={() =>
                                                router.post(`/dns-zones/${zone.id}/sync`, {}, { preserveScroll: true })
                                            }
                                            className="gap-2 text-xs"
                                        >
                                            <RefreshCw className="size-3.5" /> Sync records
                                        </DropdownMenuItem>
                                        <DropdownMenuItem
                                            onClick={() => void copyText(zone.zone_id)}
                                            className="gap-2 text-xs"
                                        >
                                            <Copy className="size-3.5" /> Copy zone ID
                                        </DropdownMenuItem>
                                    </RowMenu>
                                </Td>
                            </Tr>
                        ))}
                    </DataTable>
                )}
            </ListRegion>
        </>
    );
}
