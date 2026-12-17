import { toast } from '../lib/toast';
import { useEnvironmentSecrets, useServiceSecrets } from '../lib/serviceSecrets';
import { FormErrors } from '../components/shared/FormErrors';
import { useDeploymentFallbackPolling } from '../hooks/useDeploymentFallbackPolling';
import { Head, router, useForm } from '@inertiajs/react';
import {
    Box,
    ChevronDown,
    CircleSlash,
    Database,
    KeyRound,
    Layers,
    Layers2,
    LayoutTemplate,
    Package,
    Pencil,
    Plus,
    Search,
    Trash2,
} from 'lucide-react';
import { type FormEvent, useEffect, useMemo, useState } from 'react';
import { type EnvRow, EnvRowsCard, parseEnv, serializeEnv } from '../components/projects/EnvRowsCard';
import {
    VARIABLES_BODY_CLS,
    VARIABLES_FOOTER_CLS,
    VARIABLES_SHEET_CLS,
    VariablesSheetHeader,
} from '../components/projects/VariablesSheetHeader';
import { CreateServiceSheet, RESOURCE_PRESETS } from '../components/projects/CreateServiceSheet';
import { ServiceCard, type ServiceCardData } from '../components/projects/ServiceCard';
import { ServerTerminalModal } from '../components/lazy';
import { terminalTarget } from '../components/shared/compose';
import { type LiveContainer, liveStatus, sumUsage, useLiveContainers } from '../components/shared/liveContainers';
import { statsFromService } from '../components/shared/serviceStats';
import { useRetained } from '../hooks/useRetained';
import { TemplateGallerySheet } from '../components/projects/TemplateGallerySheet';
import { WizardField } from '../components/shared/StepTimeline';
import { ServiceLogViewer } from '../components/services/ServiceLogViewer';
import { ConfirmDialog, ToolbarSearch } from '../components/ListKit';
import {
    type BulkAction,
    BulkActionsBar,
    SORT_OPTIONS,
    type ServiceSort,
    ServerFilter,
    ServiceTypeFilter,
    SortFilter,
    StatusFilter,
    serviceType,
    sortServices,
    useStoredChoice,
} from '../components/projects/ServiceListControls';
import { Button } from '../components/ui/button';
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from '../components/ui/dropdown';
import { SearchSelect } from '../components/ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { cn } from '../lib/utils';
import { setPageContext } from '../lib/pageContextNav';
import { ServiceIcon } from '../components/shared/ServiceIcon';
import { GitSourceFields } from '../components/shared/GitSourceFields';
import { DockerIcon } from '../components/icons/BrandLogos';
import { registryOption, serverOption } from '../components/shared/ResourceIcons';
import { iconOption } from '../components/shared/OptionIcons';

type ServiceKind = 'app' | 'compose' | 'database';

interface EnvironmentItem {
    id: number;
    project_id: number;
    name: string;
    description: string | null;
    has_env_vars: boolean;
}

interface ServiceItem {
    id: number;
    project_id: number;
    environment_id: number | null;
    server_id: number | null;
    git_provider_id: number | null;
    registry_id: number | null;
    name: string;
    kind: ServiceKind;
    status: string;
    has_active_deployment: boolean;
    description: string | null;
    cpu_limit: string | null;
    memory_limit: string | null;
    compose_type: string | null;
    template_id: string | null;
    template_logo: string | null;
    runtime: string | null;
    db_kind: string | null;
    db_name: string | null;
    db_user: string | null;
    repo_url: string | null;
    source_type?: string | null;
    branch: string;
    dockerfile_path: string | null;
    build_command: string | null;
    start_command: string | null;
    auto_deploy: boolean;
    image: string | null;
    compose_yaml: string | null;
    domain: string | null;
    port: number | null;
    has_env_vars: boolean;
    last_deployed_at: string | null;
    created_at?: string;
    updated_at?: string;
    stats_cpu_percent?: number | null;
    stats_mem_used?: number | null;
    stats_mem_limit?: number | null;
    stats_at?: string | null;
}

interface ServerItem {
    id: number;
    name: string;
    host: string;
    port: number;
    username: string;
    is_local?: boolean | null;
    status: string;
    os_info?: string | null;
}

interface GitProviderItem {
    id: number;
    name: string;
    provider_type: string;
    account_login?: string | null;
    account_avatar_url?: string | null;
    account_url?: string | null;
    account_type?: string | null;
}

interface RegistryItem {
    id: number;
    name: string;
    url: string;
}

interface VaultProviderItem {
    id: number;
    name: string;
    kind: string;
}

interface ProjectItem {
    id: number;
    name: string;
    slug: string;
    description: string | null;
}

interface ProjectShowProps {
    project: ProjectItem;
    environments: EnvironmentItem[];
    services: ServiceItem[];
    servers: ServerItem[];
    gitProviders: GitProviderItem[];
    registries: RegistryItem[];
    vaultProviders: VaultProviderItem[];
}

type CreateOptionKind = ServiceKind | 'template';

const INPUT_CLS =
    'flex h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50';
const TEXTAREA_CLS =
    'flex w-full rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50';

const CREATE_OPTIONS: {
    id: CreateOptionKind;
    title: string;
    description: string;
    icon: typeof Box;
}[] = [
    {
        id: 'app',
        title: 'Application',
        description: 'Git repo, Dockerfile, Nixpacks or static build.',
        icon: Box,
    },
    {
        id: 'compose',
        title: 'Compose Stack',
        description: 'Multi-container app from docker-compose.yml.',
        icon: Layers2,
    },
    {
        id: 'database',
        title: 'Database',
        description: 'PostgreSQL, MySQL, MariaDB, MongoDB, Redis.',
        icon: Database,
    },
    {
        id: 'template',
        title: 'Template',
        description: 'Ready-made app blueprints — one-click deploy.',
        icon: LayoutTemplate,
    },
];

function detectPlan(cpu: string | null, mem: string | null): string {
    if (!cpu && !mem) return 'default';
    const found = RESOURCE_PRESETS.find((p) => p.cpu === cpu && p.mem === mem);
    return found ? found.id : 'custom';
}

export default function ProjectShow({
    project,
    environments,
    services,
    servers,
    gitProviders,
    registries,
    vaultProviders,
}: ProjectShowProps) {
    useEffect(() => {
        setPageContext({
            breadcrumbs: [{ label: 'Projects', href: '/projects' }, { label: project.name }],
        });
        return () => setPageContext(null);
    }, [project.name]);

    useDeploymentFallbackPolling(
        services.some((service) => service.has_active_deployment),
        ['services'],
    );

    const { containersFor, feeds } = useLiveContainers(services.map((s) => s.server_id));
    const [selectedEnvId, setSelectedEnvId] = useState<number | null>(environments[0]?.id ?? null);
    const [searchQuery, setSearchQuery] = useState('');
    const [typeFilters, setTypeFilters] = useState<string[]>([]);
    const [serverFilter, setServerFilter] = useState('all');
    const [sort, setSort] = useStoredChoice<ServiceSort>(
        'project-services-sort',
        'newest',
        SORT_OPTIONS.map((option) => option.value),
    );
    const [selectedIds, setSelectedIds] = useState<number[]>([]);
    const [confirmBulk, setConfirmBulk] = useState<BulkAction | null>(null);
    const [statusFilter, setStatusFilter] = useState('all');

    // Create Service Wizard Sheet state
    const [createKind, setCreateKind] = useState<ServiceKind>('app');
    const [createOpen, setCreateOpen] = useState(false);
    const [templateGalleryOpen, setTemplateGalleryOpen] = useState(false);

    // Edit Service Sheet state
    const [editingService, setEditingService] = useState<ServiceItem | null>(null);
    // Outlives editingService so the sheet keeps its content while sliding out.
    const [shownService, setShownService] = useState<ServiceItem | null>(null);
    if (editingService && editingService !== shownService) setShownService(editingService);

    // Create Environment Sheet state
    const [envSheetOpen, setEnvSheetOpen] = useState(false);
    const [editingEnv, setEditingEnv] = useState<EnvironmentItem | null>(null);

    // Env Vars quick modal/sheet
    const [envVarsSheetOpen, setEnvVarsSheetOpen] = useState(false);

    const [logsTarget, setLogsTarget] = useState<ServiceItem | null>(null);
    const shownLogs = useRetained(logsTarget);
    const [terminalService, setTerminalTarget] = useState<ServiceCardData | null>(null);
    const terminalServer = servers.find((s) => s.id === terminalService?.server_id) ?? null;

    const activeEnv = useMemo(
        () => environments.find((e) => e.id === selectedEnvId) ?? environments[0] ?? null,
        [environments, selectedEnvId],
    );

    const envServices = useMemo(() => {
        if (!activeEnv) return services;
        return services.filter((s) => s.environment_id === activeEnv.id || s.environment_id === null);
    }, [services, activeEnv]);

    const liveServices = envServices.map((s) => ({
        ...s,
        status: liveStatus(s.status, containersFor(s), s.has_active_deployment),
    }));

    const usageOf = (service: ServiceItem) => {
        const containers = containersFor(service);
        return containers ? sumUsage(containers) : statsFromService(service);
    };

    const filteredServices = (() => {
        const q = searchQuery.trim().toLowerCase();
        const matches = liveServices.filter((s) => {
            if (q) {
                const haystack = [s.name, s.image, s.repo_url, s.template_id, s.description]
                    .filter(Boolean)
                    .join(' ')
                    .toLowerCase();
                if (!haystack.includes(q)) return false;
            }
            if (typeFilters.length > 0 && !typeFilters.includes(serviceType(s))) return false;
            if (
                serverFilter === 'none'
                    ? s.server_id !== null
                    : serverFilter !== 'all' && s.server_id !== Number(serverFilter)
            )
                return false;
            if (statusFilter !== 'all' && s.status.toLowerCase() !== statusFilter) return false;
            return true;
        });
        return sortServices(matches, sort);
    })();

    const selectedServices = filteredServices.filter((s) => selectedIds.includes(s.id));
    const toggleSelected = (service: { id: number }) =>
        setSelectedIds((ids) =>
            ids.includes(service.id) ? ids.filter((id) => id !== service.id) : [...ids, service.id],
        );

    const runBulk = (action: BulkAction) => {
        const ids = selectedServices.map((s) => s.id);
        const options = {
            preserveScroll: true,
            onSuccess: () => setSelectedIds([]),
            onError: (errors: Record<string, string>) => toast.error(Object.values(errors)[0]),
        };
        if (action === 'delete') router.delete('/service-bulk-actions', { data: { ids }, ...options });
        else router.post('/service-bulk-actions', { action, ids }, options);
    };

    const bulkNoun = selectedServices.length === 1 ? 'service' : 'services';

    const openCreateWizard = (kind: CreateOptionKind) => {
        if (kind === 'template') {
            setTemplateGalleryOpen(true);
            return;
        }
        setCreateKind(kind);
        setCreateOpen(true);
    };

    const deleteEnv = (env: EnvironmentItem) => {
        if (!confirm(`Delete environment "${env.name}"?`)) return;
        router.delete(`/environments/${env.id}`, {
            preserveScroll: true,
            onError: (errors) => toast.error(Object.values(errors)[0]),
        });
    };

    return (
        <>
            <Head title={project.name} />
            {feeds}
            <div className="flex w-full flex-1 flex-col gap-6">
                {/* SectionHeader matching openoxide */}
                <div className="flex flex-col gap-3 pb-1 sm:flex-row sm:items-center sm:justify-between">
                    <div className="min-w-0">
                        <div className="flex items-center gap-2">
                            <h1 className="truncate text-lg font-semibold tracking-tight text-foreground">
                                {project.name}
                            </h1>
                            {activeEnv?.name && (
                                <span className="shrink-0 rounded-md bg-foreground/[0.05] px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                                    {activeEnv.name}
                                </span>
                            )}
                        </div>
                        <p className="mt-0.5 text-xs text-muted-foreground">
                            {project.description ||
                                'Applications, compose stacks and databases deployed from this project.'}
                        </p>
                    </div>

                    <div className="flex shrink-0 items-center gap-2">
                        <Button
                            variant="outline"
                            size="icon"
                            aria-label="Environment Variables"
                            title="Environment Variables"
                            onClick={() => setEnvVarsSheetOpen(true)}
                            className="size-9"
                        >
                            <KeyRound className="size-4" />
                        </Button>

                        <DropdownMenu>
                            <DropdownMenuTrigger
                                render={
                                    <Button className="h-9 gap-1.5 px-3 text-sm font-medium">
                                        <Plus className="size-3.5" />
                                        New
                                        <ChevronDown className="size-3.5 opacity-60" />
                                    </Button>
                                }
                            />
                            <DropdownMenuContent align="end" className="min-w-[340px] p-1.5">
                                <div className="grid grid-cols-2 gap-1">
                                    {CREATE_OPTIONS.map((o) => (
                                        <DropdownMenuItem
                                            key={o.id}
                                            onClick={() => openCreateWizard(o.id)}
                                            className="flex-col items-start gap-0.5 rounded-lg px-2.5 py-2"
                                        >
                                            <span className="flex items-center gap-1.5">
                                                <o.icon className="size-4 text-muted-foreground" />
                                                <span className="text-[13px] font-medium text-foreground">
                                                    {o.title}
                                                </span>
                                            </span>
                                            <span className="ps-[22px] text-[11px] leading-snug text-muted-foreground">
                                                {o.description}
                                            </span>
                                        </DropdownMenuItem>
                                    ))}
                                </div>
                            </DropdownMenuContent>
                        </DropdownMenu>
                    </div>
                </div>

                {/* One-line toolbar: env switcher · search + filters */}
                <div className="flex w-full flex-wrap items-center gap-2">
                    <div className="flex shrink-0 items-center gap-1.5">
                        <SearchSelect
                            searchable
                            variant="toolbar"
                            aria-label="Environment"
                            active
                            searchPlaceholder="Search environments…"
                            placeholder="Select Environment"
                            value={activeEnv ? String(activeEnv.id) : 'none'}
                            onValueChange={(val) => {
                                if (val === 'create') {
                                    setEnvSheetOpen(true);
                                } else if (val !== 'none') {
                                    setSelectedEnvId(Number(val));
                                }
                            }}
                            options={[
                                ...environments.map((env) => ({
                                    value: String(env.id),
                                    label: env.name === 'production' ? `${env.name} (Default)` : env.name,
                                    icon: <Layers className="size-3.5 text-muted-foreground" />,
                                    actions: [
                                        {
                                            label: `Edit ${env.name}`,
                                            icon: <Pencil className="size-3.5" />,
                                            onClick: () => setEditingEnv(env),
                                        },
                                        ...(env.name !== 'production' && environments.length > 1
                                            ? [
                                                  {
                                                      label: `Delete ${env.name}`,
                                                      icon: <Trash2 className="size-3.5" />,
                                                      destructive: true,
                                                      onClick: () => deleteEnv(env),
                                                  },
                                              ]
                                            : []),
                                    ],
                                })),
                                {
                                    value: 'create',
                                    label: 'New Environment',
                                    icon: <Plus className="size-3.5 text-primary" />,
                                },
                            ]}
                        />
                    </div>

                    <div className="contents">
                        <ToolbarSearch placeholder="Search services..." value={searchQuery} onChange={setSearchQuery} />

                        <div className="contents">
                            <ServiceTypeFilter value={typeFilters} onChange={setTypeFilters} />
                            <ServerFilter value={serverFilter} onChange={setServerFilter} servers={servers} />
                            <StatusFilter value={statusFilter} onChange={setStatusFilter} />
                            <SortFilter value={sort} onChange={setSort} />
                        </div>
                    </div>
                </div>

                {
                    /* Services Grid / Empty State */ envServices.length === 0 ? (
                        <div className="flex flex-col items-center justify-center rounded-xl border bg-card py-20 backdrop-blur-[2px]">
                            <Box className="mb-3 size-12 text-muted-foreground/45" />
                            <h2 className="text-sm font-bold text-foreground">No services configured</h2>
                            <p className="mt-1 text-xs text-muted-foreground">
                                Deploy an application, compose stack, or database in{' '}
                                {activeEnv?.name || 'this environment'}.
                            </p>
                            <Button
                                onClick={() => openCreateWizard('app')}
                                className="mt-4 h-9 gap-1.5 rounded-lg px-4 text-xs font-semibold shadow-lg shadow-primary/10"
                            >
                                <Plus className="size-3.5" />
                                Create Your First Service
                            </Button>
                        </div>
                    ) : filteredServices.length === 0 ? (
                        <div className="flex flex-col items-center justify-center rounded-xl border bg-card/40 py-16">
                            <Search className="mb-2.5 size-8 text-muted-foreground/40" />
                            <p className="text-xs font-semibold text-muted-foreground">
                                No services match your filters
                            </p>
                        </div>
                    ) : (
                        <div className="grid animate-in grid-cols-[repeat(auto-fill,minmax(min(100%,17rem),1fr))] gap-3 duration-200 fade-in">
                            {filteredServices.map((srv) => (
                                <ServiceCard
                                    key={`${srv.kind}-${srv.id}`}
                                    service={srv}
                                    servers={servers}
                                    containers={containersFor(srv)}
                                    stats={usageOf(srv)}
                                    onOpenLogs={(target) => setLogsTarget(target as ServiceItem)}
                                    onOpenTerminal={setTerminalTarget}
                                    selected={selectedIds.includes(srv.id)}
                                    selecting={selectedServices.length > 0}
                                    onToggleSelect={toggleSelected}
                                />
                            ))}
                        </div>
                    )
                }

                {selectedServices.length > 0 && (
                    <BulkActionsBar
                        count={selectedServices.length}
                        total={filteredServices.length}
                        onSelectAll={() => setSelectedIds(filteredServices.map((s) => s.id))}
                        onClear={() => setSelectedIds([])}
                        onAction={(action) => (action === 'delete' ? setConfirmBulk(action) : runBulk(action))}
                    />
                )}
            </div>

            <ConfirmDialog
                open={confirmBulk === 'delete'}
                onClose={() => setConfirmBulk(null)}
                onConfirm={() => {
                    setConfirmBulk(null);
                    runBulk('delete');
                }}
                title={`Delete ${selectedServices.length} ${bulkNoun}?`}
                description="They are removed from their servers and cannot be recovered."
                confirmLabel="Delete"
            />

            {/* Create Service Sheet */}
            <CreateServiceSheet
                open={createOpen}
                kind={createKind}
                project={project}
                activeEnv={activeEnv}
                environments={environments}
                servers={servers}
                vaultProviders={vaultProviders}
                onClose={() => setCreateOpen(false)}
            />

            {/* Service Template Gallery Sheet */}
            <TemplateGallerySheet
                open={templateGalleryOpen}
                onClose={() => setTemplateGalleryOpen(false)}
                projectId={project.id}
                activeEnvId={activeEnv?.id ?? null}
                environments={environments}
                servers={servers}
            />

            {/* Edit Service Sheet */}
            <EditServiceSheet
                open={editingService !== null}
                service={shownService}
                environments={environments}
                servers={servers}
                gitProviders={gitProviders}
                registries={registries}
                vaultProviders={vaultProviders}
                onClose={() => setEditingService(null)}
            />

            {/* Create Environment Sheet */}
            <CreateEnvSheet
                open={envSheetOpen || editingEnv !== null}
                projectId={project.id}
                environment={editingEnv}
                onClose={() => {
                    setEnvSheetOpen(false);
                    setEditingEnv(null);
                }}
            />

            {/* Environment Variables Sheet (matching openoxide EnvVariablesSheet + EnvRowsCard) */}
            {activeEnv && (
                <EnvVariablesSheet
                    key={activeEnv.id}
                    open={envVarsSheetOpen}
                    onClose={() => setEnvVarsSheetOpen(false)}
                    activeEnv={activeEnv}
                    vaultProviders={vaultProviders}
                />
            )}

            <ServerTerminalModal
                server={terminalServer}
                container={terminalService ? terminalContainer(terminalService, containersFor(terminalService)) : null}
                onClose={() => setTerminalTarget(null)}
            />

            {/* Logs Sheet */}
            <Sheet open={!!logsTarget} onOpenChange={(o) => !o && setLogsTarget(null)}>
                <SheetContent side="right" className="overflow-hidden p-0 sm:data-[side=right]:max-w-[920px]">
                    <SheetHeader className="gap-2.5 pr-14">
                        <SheetTitle className="flex items-center gap-2">
                            {shownLogs && <ServiceIcon service={shownLogs} />}
                            Container Logs — {shownLogs?.name}
                        </SheetTitle>
                        <SheetDescription>Recent docker logs fetched via SSH from the target server.</SheetDescription>
                    </SheetHeader>
                    {shownLogs && (
                        <ServiceLogViewer
                            key={shownLogs.id}
                            service={shownLogs}
                            containers={containersFor(shownLogs)}
                            className="flex-1"
                        />
                    )}
                </SheetContent>
            </Sheet>
        </>
    );
}

function terminalContainer(service: ServiceCardData, live: LiveContainer[] | null) {
    const target = terminalTarget(service);
    const running = service.kind === 'compose' ? (live ?? []).flatMap((c) => (c.service ? [c.service] : [])) : [];
    return running.length > 0 ? { ...target, composeServices: running } : target;
}

type EditServiceProps = {
    service: ServiceItem;
    environments: EnvironmentItem[];
    servers: ServerItem[];
    gitProviders: GitProviderItem[];
    registries: RegistryItem[];
    vaultProviders: VaultProviderItem[];
    onClose: () => void;
};

// The Sheet stays mounted and unkeyed so it can animate; the form mounts with the popup.
function EditServiceSheet({
    open,
    service,
    ...props
}: Omit<EditServiceProps, 'service'> & {
    open: boolean;
    service: ServiceItem | null;
}) {
    return (
        <Sheet open={open} onOpenChange={(o) => !o && props.onClose()}>
            <SheetContent>{service && <EditServiceForm key={service.id} service={service} {...props} />}</SheetContent>
        </Sheet>
    );
}

function EditServiceForm({
    service,
    environments,
    servers,
    gitProviders,
    registries,
    vaultProviders,
    onClose,
}: EditServiceProps) {
    const initialPlan = detectPlan(service.cpu_limit, service.memory_limit);
    const [plan, setPlan] = useState(initialPlan);
    const [customCpu, setCustomCpu] = useState(service.cpu_limit ?? '');
    const [customMem, setCustomMem] = useState(service.memory_limit ?? '');
    // Env values are not in the page props; until they load, `env_vars` is left out of the save.
    const { secrets, failed: secretsFailed } = useServiceSecrets(service.id, true);
    const savedEnv = secrets?.env_vars ?? '';
    const [envRows, setEnvRows] = useState<EnvRow[]>([]);

    const updateEnvRows = (updater: (prev: EnvRow[]) => EnvRow[]) => {
        setEnvRows((prev) => {
            const next = updater(prev);
            form.setData('env_vars', serializeEnv(next));
            return next;
        });
    };

    const form = useForm({
        environment_id: service.environment_id ? String(service.environment_id) : '',
        server_id: service.server_id ? String(service.server_id) : 'none',
        git_provider_id: service.git_provider_id ? String(service.git_provider_id) : '',
        registry_id: service.registry_id ? String(service.registry_id) : '',
        name: service.name,
        kind: service.kind,
        description: service.description ?? '',
        cpu_limit: service.cpu_limit ?? '',
        memory_limit: service.memory_limit ?? '',
        compose_type: service.compose_type ?? 'DOCKER-COMPOSE',
        db_kind: service.db_kind ?? 'postgres',
        db_name: service.db_name ?? '',
        db_user: service.db_user ?? '',
        db_password: '',
        git_repo: service.repo_url ?? '',
        git_branch: service.branch ?? 'main',
        dockerfile_path: service.dockerfile_path ?? 'Dockerfile',
        build_command: service.build_command ?? '',
        start_command: service.start_command ?? '',
        auto_deploy: service.auto_deploy,
        docker_image: service.image ?? '',
        compose_yaml: service.compose_yaml ?? '',
        domain: service.domain ?? '',
        port: service.port ? String(service.port) : '',
        env_vars: '',
    });

    useEffect(() => {
        if (!secrets) return;
        setEnvRows(parseEnv(secrets.env_vars));
        form.setData('env_vars', secrets.env_vars);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [secrets]);

    const handleSubmit = (e: FormEvent) => {
        e.preventDefault();
        form.transform((data) => ({
            environment_id: data.environment_id ? Number(data.environment_id) : null,
            server_id: data.server_id === 'none' ? null : Number(data.server_id),
            git_provider_id: data.git_provider_id ? Number(data.git_provider_id) : null,
            registry_id: data.registry_id ? Number(data.registry_id) : null,
            name: data.name,
            description: data.description,
            kind: data.kind,
            image: data.docker_image,
            repo_url: data.git_repo,
            branch: data.git_branch,
            dockerfile_path: data.dockerfile_path,
            compose_yaml: data.compose_yaml,
            compose_type: data.compose_type,
            cpu_limit: data.cpu_limit,
            memory_limit: data.memory_limit,
            db_kind: data.db_kind,
            db_name: data.db_name,
            db_user: data.db_user,
            db_password: data.db_password,
            build_command: data.build_command,
            start_command: data.start_command,
            auto_deploy: data.auto_deploy,
            port: data.port.trim() ? Number(data.port) : 3000,
            domain: data.domain,
            ...(secrets ? { env_vars: data.env_vars } : {}),
        }));
        form.patch(`/services/${service.id}`, {
            preserveScroll: true,
            onSuccess: () => onClose(),
        });
    };

    return (
        <>
            <SheetHeader>
                <SheetTitle className="flex items-center gap-2">
                    <ServiceIcon service={service} />
                    Configure {service.name}
                </SheetTitle>
                <SheetDescription>Update settings, resources, environment, and deployment options.</SheetDescription>
            </SheetHeader>

            <form id="edit-service-form" onSubmit={handleSubmit} className="flex-1 space-y-4 overflow-y-auto px-6 py-5">
                {Object.keys(form.errors).length > 0 && (
                    <div className="rounded-lg border border-red-500/30 bg-red-500/10 px-3 py-2 text-xs text-red-700 dark:text-red-400">
                        {Object.values(form.errors).join(' · ')}
                    </div>
                )}
                <div className="grid grid-cols-2 gap-3">
                    <WizardField label="Environment">
                        <SearchSelect
                            aria-label="Environment"
                            searchPlaceholder="Search environments…"
                            value={form.data.environment_id || 'none'}
                            onValueChange={(v) => form.setData('environment_id', v === 'none' ? '' : v)}
                            searchable
                            options={environments.map((ev) => iconOption(String(ev.id), ev.name, Layers))}
                        />
                    </WizardField>
                    <WizardField label="Server">
                        <SearchSelect
                            searchable
                            aria-label="Server"
                            searchPlaceholder="Search servers…"
                            value={form.data.server_id}
                            onValueChange={(v) => form.setData('server_id', v)}
                            options={[iconOption('none', 'No server', CircleSlash), ...servers.map(serverOption)]}
                        />
                    </WizardField>
                </div>

                <WizardField label="Name" required>
                    <input
                        required
                        value={form.data.name}
                        onChange={(e) => form.setData('name', e.target.value)}
                        className={INPUT_CLS}
                    />
                </WizardField>

                <WizardField label="Description" optional>
                    <textarea
                        rows={2}
                        value={form.data.description}
                        onChange={(e) => form.setData('description', e.target.value)}
                        className={TEXTAREA_CLS}
                    />
                </WizardField>

                <WizardField label="Resources">
                    <div className="grid grid-cols-3 gap-1.5">
                        {RESOURCE_PRESETS.map((p) => (
                            <button
                                key={p.id}
                                type="button"
                                onClick={() => {
                                    setPlan(p.id);
                                    form.setData((d) => ({
                                        ...d,
                                        cpu_limit: p.cpu,
                                        memory_limit: p.mem,
                                    }));
                                }}
                                className={cn(
                                    'rounded-lg border px-2.5 py-2 text-left text-xs transition-colors',
                                    plan === p.id
                                        ? 'border-primary/40 bg-primary/10 font-medium text-foreground'
                                        : 'border-border/60 text-muted-foreground hover:border-border',
                                )}
                            >
                                <div>{p.label}</div>
                                <div className="font-mono text-[10px] opacity-75">
                                    {p.cpu}c · {p.mem}
                                </div>
                            </button>
                        ))}
                        <button
                            type="button"
                            onClick={() => setPlan('custom')}
                            className={cn(
                                'rounded-lg border px-2.5 py-2 text-left text-xs transition-colors',
                                plan === 'custom'
                                    ? 'border-primary/40 bg-primary/10 font-medium text-foreground'
                                    : 'border-border/60 text-muted-foreground hover:border-border',
                            )}
                        >
                            Custom
                        </button>
                        <button
                            type="button"
                            onClick={() => {
                                setPlan('default');
                                form.setData((d) => ({
                                    ...d,
                                    cpu_limit: '',
                                    memory_limit: '',
                                }));
                            }}
                            className={cn(
                                'rounded-lg border px-2.5 py-2 text-left text-xs transition-colors',
                                plan === 'default'
                                    ? 'border-primary/40 bg-primary/10 font-medium text-foreground'
                                    : 'border-border/60 text-muted-foreground hover:border-border',
                            )}
                        >
                            No limits
                        </button>
                    </div>
                    {plan === 'custom' && (
                        <div className="mt-2 grid grid-cols-2 gap-2">
                            <input
                                placeholder="vCPU (e.g. 0.5)"
                                value={customCpu}
                                onChange={(e) => {
                                    setCustomCpu(e.target.value);
                                    form.setData('cpu_limit', e.target.value);
                                }}
                                className={INPUT_CLS}
                            />
                            <input
                                placeholder="Memory (e.g. 512m)"
                                value={customMem}
                                onChange={(e) => {
                                    setCustomMem(e.target.value);
                                    form.setData('memory_limit', e.target.value);
                                }}
                                className={INPUT_CLS}
                            />
                        </div>
                    )}
                </WizardField>

                {service.kind === 'app' && (
                    <>
                        <GitSourceFields
                            providers={gitProviders}
                            providerId={form.data.git_provider_id}
                            repoUrl={form.data.git_repo}
                            branch={form.data.git_branch}
                            onProviderChange={(id) => form.setData('git_provider_id', id)}
                            onRepoChange={(url) => form.setData((d) => ({ ...d, git_repo: url }))}
                            onBranchChange={(branch) => form.setData((d) => ({ ...d, git_branch: branch }))}
                        />
                        <div className="grid grid-cols-2 gap-3">
                            <WizardField label="Registry">
                                <SearchSelect
                                    searchable
                                    aria-label="Registry"
                                    searchPlaceholder="Search registries…"
                                    value={form.data.registry_id || 'none'}
                                    onValueChange={(v) => form.setData('registry_id', v === 'none' ? '' : v)}
                                    options={[
                                        iconOption('none', 'Default', Package),
                                        ...registries.map(registryOption),
                                    ]}
                                />
                            </WizardField>
                            <WizardField label="Dockerfile">
                                <input
                                    value={form.data.dockerfile_path}
                                    onChange={(e) => form.setData('dockerfile_path', e.target.value)}
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </WizardField>
                        </div>
                        <div className="grid grid-cols-2 gap-3">
                            <WizardField label="Build Command">
                                <input
                                    value={form.data.build_command}
                                    onChange={(e) => form.setData('build_command', e.target.value)}
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </WizardField>
                            <WizardField label="Start Command">
                                <input
                                    value={form.data.start_command}
                                    onChange={(e) => form.setData('start_command', e.target.value)}
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </WizardField>
                        </div>
                        <WizardField label="Docker Image">
                            <input
                                value={form.data.docker_image}
                                onChange={(e) => form.setData('docker_image', e.target.value)}
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </WizardField>
                    </>
                )}

                {service.kind === 'compose' && (
                    <>
                        <WizardField label="Compose Type">
                            <SearchSelect
                                aria-label="Compose Type"
                                value={form.data.compose_type}
                                onValueChange={(v) => form.setData('compose_type', v)}
                                options={[
                                    {
                                        value: 'DOCKER-COMPOSE',
                                        label: 'Docker Compose',
                                        icon: <DockerIcon className="size-4" />,
                                    },
                                    {
                                        value: 'STACK',
                                        label: 'Docker Stack (Swarm)',
                                        icon: <Layers className="size-4 text-muted-foreground" />,
                                    },
                                ]}
                            />
                        </WizardField>
                        <WizardField label="Compose YAML">
                            <textarea
                                rows={6}
                                value={form.data.compose_yaml}
                                onChange={(e) => form.setData('compose_yaml', e.target.value)}
                                className={cn(TEXTAREA_CLS, 'font-mono text-xs')}
                            />
                        </WizardField>
                    </>
                )}

                {service.kind === 'database' && (
                    <>
                        <div className="grid grid-cols-2 gap-3">
                            <WizardField label="Database Name">
                                <input
                                    value={form.data.db_name}
                                    onChange={(e) => form.setData('db_name', e.target.value)}
                                    className={INPUT_CLS}
                                />
                            </WizardField>
                            <WizardField label="Database User">
                                <input
                                    value={form.data.db_user}
                                    onChange={(e) => form.setData('db_user', e.target.value)}
                                    className={INPUT_CLS}
                                />
                            </WizardField>
                        </div>
                        <WizardField label="New Password (leave blank to keep)">
                            <input
                                type="password"
                                autoComplete="new-password"
                                placeholder="••••••••"
                                value={form.data.db_password}
                                onChange={(e) => form.setData('db_password', e.target.value)}
                                className={INPUT_CLS}
                            />
                        </WizardField>
                        <WizardField label="Docker Image">
                            <input
                                value={form.data.docker_image}
                                onChange={(e) => form.setData('docker_image', e.target.value)}
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </WizardField>
                    </>
                )}

                <div className="grid grid-cols-2 gap-3">
                    <WizardField label="Port">
                        <input
                            type="number"
                            value={form.data.port}
                            onChange={(e) => form.setData('port', e.target.value)}
                            className={INPUT_CLS}
                        />
                    </WizardField>
                    <WizardField label="Domain">
                        <input
                            value={form.data.domain}
                            onChange={(e) => form.setData('domain', e.target.value)}
                            className={INPUT_CLS}
                        />
                    </WizardField>
                </div>

                <WizardField
                    label="Environment Variables"
                    hint={
                        vaultProviders.length > 0
                            ? 'Vault secrets syntax supported: KEY=vault://secret/path'
                            : undefined
                    }
                >
                    {secrets ? (
                        <EnvRowsCard
                            rows={envRows}
                            onRowsChange={updateEnvRows}
                            fileName={`${service.name}.env`}
                            isModified={serializeEnv(envRows) !== serializeEnv(parseEnv(savedEnv))}
                        />
                    ) : (
                        <p className="text-xs text-muted-foreground">
                            {secretsFailed ? 'Could not load the environment variables.' : 'Loading…'}
                        </p>
                    )}
                </WizardField>
                <FormErrors errors={form.errors} />
            </form>

            <SheetFooter className="justify-between">
                <Button
                    variant="outline"
                    className="text-red-700 hover:bg-red-500/10 hover:text-red-800 dark:text-red-400 dark:hover:text-red-300"
                    onClick={() => {
                        if (confirm(`Delete service "${service.name}"?`)) {
                            router.delete(`/services/${service.id}`, {
                                preserveScroll: true,
                                onSuccess: () => onClose(),
                            });
                        }
                    }}
                >
                    Delete
                </Button>
                <Button type="submit" form="edit-service-form" disabled={form.processing}>
                    Save Changes
                </Button>
            </SheetFooter>
        </>
    );
}

function CreateEnvSheet({
    open,
    projectId,
    environment: target,
    onClose,
}: {
    open: boolean;
    projectId: number;
    environment: EnvironmentItem | null;
    onClose: () => void;
}) {
    // Only follows the target while open, so the title does not flip mid-slide when it is cleared on close.
    const [environment, setEnvironment] = useState(target);
    if (open && target !== environment) setEnvironment(target);
    const form = useForm({ name: '', description: '' });
    const { setData, reset } = form;

    useEffect(() => {
        if (open)
            setData({
                name: environment?.name ?? '',
                description: environment?.description ?? '',
            });
    }, [open, environment, setData]);

    const submit = (e: FormEvent) => {
        e.preventDefault();
        const options = {
            preserveScroll: true,
            onSuccess: () => {
                reset();
                onClose();
            },
        };
        if (environment) form.patch(`/environments/${environment.id}`, options);
        else form.post(`/projects/${projectId}/environments`, options);
    };

    return (
        <Sheet open={open} onOpenChange={(o) => !o && onClose()}>
            <SheetContent>
                <SheetHeader>
                    <SheetTitle>{environment ? 'Edit Environment' : 'New Environment'}</SheetTitle>
                    <SheetDescription>
                        {environment
                            ? 'Rename this environment or update its description.'
                            : 'Create an isolated environment (e.g. staging, preview, qa) inside this project.'}
                    </SheetDescription>
                </SheetHeader>
                <form id="create-env-form" onSubmit={submit} className="flex-1 space-y-4 px-6 py-5">
                    <WizardField label="Name" required>
                        <input
                            autoFocus
                            required
                            placeholder="staging"
                            value={form.data.name}
                            onChange={(e) => form.setData('name', e.target.value)}
                            className={INPUT_CLS}
                        />
                        {form.errors.name && <p className="text-xs text-danger">{form.errors.name}</p>}
                    </WizardField>
                    <WizardField label="Description" optional>
                        <textarea
                            rows={2}
                            placeholder="Pre-production testing environment"
                            value={form.data.description}
                            onChange={(e) => form.setData('description', e.target.value)}
                            className={TEXTAREA_CLS}
                        />
                    </WizardField>
                </form>
                <SheetFooter>
                    <Button type="submit" form="create-env-form" disabled={form.processing || !form.data.name.trim()}>
                        {environment ? 'Save Changes' : 'Create Environment'}
                    </Button>
                </SheetFooter>
            </SheetContent>
        </Sheet>
    );
}

function EnvVariablesSheet({
    open,
    onClose,
    activeEnv,
    vaultProviders,
}: {
    open: boolean;
    onClose: () => void;
    activeEnv: EnvironmentItem;
    vaultProviders: VaultProviderItem[];
}) {
    const { envVars, failed: loadFailed } = useEnvironmentSecrets(activeEnv.id, open);
    const saved = envVars ?? '';
    const [rows, setRows] = useState<EnvRow[]>([]);
    const form = useForm({ env_vars: '' });
    // Rows are seeded from the on-demand fetch each time the sheet opens; until then saving is disabled.
    useEffect(() => {
        if (envVars === null) return;
        setRows(parseEnv(envVars));
        form.clearErrors();
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [envVars]);
    const isModified = envVars !== null && serializeEnv(rows) !== serializeEnv(parseEnv(saved));

    const handleSave = (e: FormEvent) => {
        e.preventDefault();
        if (!isModified || form.processing) return;

        form.transform(() => ({ env_vars: serializeEnv(rows) }));
        form.patch(`/environments/${activeEnv.id}/variables`, {
            preserveScroll: true,
            onSuccess: onClose,
        });
    };

    const fileName = `${activeEnv.name}.env`;

    return (
        <Sheet open={open} onOpenChange={(o) => !o && onClose()}>
            <SheetContent className={VARIABLES_SHEET_CLS}>
                <VariablesSheetHeader state={isModified ? 'unsaved' : null} fileName={fileName}>
                    <span className="flex items-center gap-1.5 font-medium text-foreground">
                        <Layers className="size-4" />
                        {activeEnv.name}
                    </span>
                    <span>Inherited by its services on deploy</span>
                </VariablesSheetHeader>

                <form id="env-variables-sheet-form" onSubmit={handleSave} className={VARIABLES_BODY_CLS}>
                    {envVars === null ? (
                        <p className="px-6 py-4 text-xs text-muted-foreground">
                            {loadFailed ? 'Could not load the environment variables.' : 'Loading…'}
                        </p>
                    ) : (
                        <EnvRowsCard rows={rows} onRowsChange={setRows} fileName={fileName} flush />
                    )}

                    {vaultProviders.length > 0 && (
                        <p className="shrink-0 px-6 pt-3 text-xs leading-5 text-muted-foreground">
                            Reference Vault secrets with{' '}
                            <code className="font-mono break-all text-foreground">
                                {`\${{vault.${vaultProviders[0].name}.<path>:<field>}}`}
                            </code>
                        </p>
                    )}
                    {form.errors.env_vars && (
                        <p role="alert" className="shrink-0 px-6 pt-2 text-xs text-destructive">
                            {form.errors.env_vars}
                        </p>
                    )}
                </form>

                <SheetFooter className={VARIABLES_FOOTER_CLS}>
                    <p className="mr-auto text-xs text-muted-foreground">Service values take precedence.</p>
                    <Button
                        type="submit"
                        form="env-variables-sheet-form"
                        disabled={form.processing || !isModified || envVars === null}
                        className="h-8 px-4 text-xs"
                    >
                        {form.processing ? 'Saving…' : 'Save'}
                    </Button>
                </SheetFooter>
            </SheetContent>
        </Sheet>
    );
}
