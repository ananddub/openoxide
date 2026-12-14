import { Head } from '@inertiajs/react';
import { CheckCircle2, CircleDot, Clock, History, Layers, PauseCircle, Plus, Server, XCircle } from 'lucide-react';
import { useMemo, useState } from 'react';
import { ServerOptionIcon } from '../components/OsLogo';
import { serverOption } from '../components/shared/ResourceIcons';
import { Button } from '../components/ui/button';
import { SearchSelect } from '../components/ui/search-select';
import {
    ClearFilters,
    FilterMenu,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    ViewToggle,
    useViewMode,
} from '../components/ListKit';
import { ScriptSchedules, type ScheduleTarget, type ScriptSchedule } from '../components/shared/ScriptSchedules';

const STATE_OPTIONS = [
    { value: 'all', label: 'Any state', icon: <CircleDot className="size-4 text-muted-foreground" /> },
    { value: 'active', label: 'Active', icon: <CheckCircle2 className="size-4 text-emerald-600" /> },
    { value: 'paused', label: 'Paused', icon: <PauseCircle className="size-4 text-muted-foreground" /> },
];

const RUN_OPTIONS = [
    { value: 'all', label: 'Any last run', icon: <History className="size-4 text-muted-foreground" /> },
    { value: 'succeeded', label: 'Succeeded', icon: <CheckCircle2 className="size-4 text-emerald-600" /> },
    { value: 'failed', label: 'Failed', icon: <XCircle className="size-4 text-red-500" /> },
    { value: 'never', label: 'Never run', icon: <Clock className="size-4 text-muted-foreground" /> },
];

export default function Schedules({ schedules, servers }: { schedules: ScriptSchedule[]; servers: ScheduleTarget[] }) {
    const host = servers.find((s) => s.is_local);
    const remotes = servers.filter((s) => !s.is_local);
    const [target, setTarget] = useState('all');
    const [state, setState] = useState('all');
    const [run, setRun] = useState('all');
    const [search, setSearch] = useState('');
    const [view, setView] = useViewMode('schedules', 'grid');

    const targetOptions = [
        { value: 'all', label: 'All targets', icon: <Layers className="size-4 text-muted-foreground" /> },
        {
            value: 'host',
            label: 'localhost',
            icon: host ? (
                <ServerOptionIcon server={host} />
            ) : (
                <Server className="size-4 shrink-0 text-muted-foreground" />
            ),
        },
        ...remotes.map((s) => ({ ...serverOption(s), value: `server:${s.id}`, detail: undefined })),
    ];

    const visible = useMemo(() => {
        const query = search.trim().toLowerCase();
        return schedules.filter((s) => {
            if (target === 'host' && s.scope !== 'panel') return false;
            if (target.startsWith('server:') && !(s.scope === 'server' && `server:${s.server_id}` === target))
                return false;
            if (state !== 'all' && (state === 'active') !== s.enabled) return false;
            if (run === 'never' ? s.last_status !== null : run !== 'all' && s.last_status !== run) return false;
            return !query || `${s.name} ${s.description ?? ''}`.toLowerCase().includes(query);
        });
    }, [schedules, target, state, run, search]);

    const filtered = target !== 'all' || state !== 'all' || run !== 'all' || search !== '';
    const selectedServerId = target.startsWith('server:') ? Number(target.slice('server:'.length)) : null;

    const clearFilters = () => {
        setTarget('all');
        setState('all');
        setRun('all');
        setSearch('');
    };

    return (
        <>
            <Head title="Schedules" />
            <ScriptSchedules
                schedules={visible}
                createUrl="/schedules"
                servers={servers}
                defaultServerId={selectedServerId}
                view={view}
                header={(openCreate) => (
                    <>
                        <SectionHeader
                            title="Schedules"
                            description="Cron scripts that run on the panel host or on a remote server."
                            action={
                                <Button onClick={openCreate} className="h-9 gap-1.5">
                                    <Plus className="size-3.5" />
                                    New Schedule
                                </Button>
                            }
                        />
                        <Toolbar action={<ViewToggle view={view} onChange={setView} />}>
                            <ToolbarSearch value={search} onChange={setSearch} placeholder="Search Schedules" />
                            <SearchSelect
                                variant="toolbar"
                                aria-label="Filter by target"
                                searchPlaceholder="Search targets…"
                                active={target !== 'all'}
                                value={target}
                                searchable
                                options={targetOptions}
                                onValueChange={setTarget}
                            />
                            <FilterMenu title="State" value={state} options={STATE_OPTIONS} onChange={setState} />
                            <FilterMenu title="Last run" value={run} options={RUN_OPTIONS} onChange={setRun} />
                            {filtered && <ClearFilters onClick={clearFilters} />}
                        </Toolbar>
                    </>
                )}
            />
        </>
    );
}
