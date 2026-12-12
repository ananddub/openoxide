import { toast } from '../lib/toast';
import { FormErrors } from '../components/shared/FormErrors';
import { useDeploymentFallbackPolling } from '../hooks/useDeploymentFallbackPolling';
import { Head, router, useForm } from '@inertiajs/react';
import {
    Box,
    ChevronDown,
    Database,
    Info,
    KeyRound,
    Layers,
    Layers2,
    LayoutTemplate,
    Pencil,
    Plus,
    RefreshCw,
    Rocket,
    Search,
    Trash2,
} from 'lucide-react';
import { type FormEvent, useEffect, useMemo, useState } from 'react';
import { type EnvRow, EnvRowsCard, parseEnv, serializeEnv } from '../components/projects/EnvRowsCard';
import { CreateServiceSheet, RESOURCE_PRESETS } from '../components/projects/CreateServiceSheet';
import { ServiceCard } from '../components/projects/ServiceCard';
import { liveStatus, sumUsage, useLiveContainers } from '../components/shared/liveContainers';
import { statsFromService } from '../components/shared/serviceStats';
import { TemplateGallerySheet } from '../components/projects/TemplateGallerySheet';
import { WizardField } from '../components/shared/StepTimeline';
import { LogViewer } from '../components/services/LogViewer';
import { FilterMenu, SearchInput } from '../components/ListKit';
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

type ServiceKind = 'app' | 'compose' | 'database';

interface EnvironmentItem {
    id: number;
    project_id: number;
    name: string;
    description: string | null;
    env_vars: string | null;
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
    db_kind: string | null;
    db_name: string | null;
    db_user: string | null;
    repo_url: string | null;
    branch: string;
    dockerfile_path: string | null;
    build_command: string | null;
    start_command: string | null;
    auto_deploy: boolean;
    image: string | null;
    compose_yaml: string | null;
    domain: string | null;
    port: number | null;
    env_vars: string | null;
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
    status: string;
    os_info?: string | null;
}

interface GitProviderItem {
    id: number;
    name: string;
    provider_type: string;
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
    const [typeFilter, setTypeFilter] = useState('all');
    const [statusFilter, setStatusFilter] = useState('all');

    // Create Service Wizard Sheet state
    const [createKind, setCreateKind] = useState<ServiceKind | null>(null);
    const [createOpen, setCreateOpen] = useState(false);
    const [templateGalleryOpen, setTemplateGalleryOpen] = useState(false);

    // Edit Service Sheet state
    const [editingService, setEditingService] = useState<ServiceItem | null>(null);

    // Create Environment Sheet state
    const [envSheetOpen, setEnvSheetOpen] = useState(false);
    const [editingEnv, setEditingEnv] = useState<EnvironmentItem | null>(null);

    // Env Vars quick modal/sheet
    const [envVarsSheetOpen, setEnvVarsSheetOpen] = useState(false);

    // Logs Sheet state
    const [logsTarget, setLogsTarget] = useState<ServiceItem | null>(null);
    const [logsText, setLogsText] = useState<string>('');
    const [logsLoading, setLogsLoading] = useState(false);
    const [logsError, setLogsError] = useState<string | null>(null);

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
        return liveServices.filter((s) => {
            if (q && !s.name.toLowerCase().includes(q)) return false;
            if (typeFilter !== 'all' && s.kind !== typeFilter) return false;
            if (statusFilter !== 'all' && s.status.toLowerCase() !== statusFilter) return false;
            return true;
        });
    })();

    const openCreateWizard = (kind: CreateOptionKind) => {
        if (kind === 'template') {
            setTemplateGalleryOpen(true);
            return;
        }
        setCreateKind(kind);
        setCreateOpen(true);
    };

    const openLogs = async (service: ServiceItem) => {
        setLogsTarget(service);
        setLogsText('');
        setLogsError(null);
        setLogsLoading(true);
        try {
            const res = await fetch(`/services/${service.id}/logs`, {
                headers: { Accept: 'application/json' },
            });
            const json = await res.json();
            if (!res.ok) {
                setLogsError(json.error ?? 'Failed to fetch logs');
            } else {
                setLogsText(json.logs ?? '(no log output)');
            }
        } catch (err) {
            setLogsError(err instanceof Error ? err.message : 'Network error');
        } finally {
            setLogsLoading(false);
        }
    };

    return (
        <>
            <Head title={project.name} />
            {feeds}
            <div className="flex w-full flex-col gap-6">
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
                <div className="flex w-full flex-wrap items-center gap-3">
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
                                })),
                                {
                                    value: 'create',
                                    label: 'New Environment',
                                    icon: <Plus className="size-3.5 text-primary" />,
                                },
                            ]}
                        />

                        {activeEnv && (
                            <Button
                                variant="ghost"
                                size="icon"
                                title={`Edit ${activeEnv.name}`}
                                className="size-8 text-muted-foreground"
                                onClick={() => setEditingEnv(activeEnv)}
                            >
                                <Pencil className="size-3.5" />
                            </Button>
                        )}

                        {activeEnv && activeEnv.name !== 'production' && (
                            <Button
                                variant="ghost"
                                size="icon"
                                title={`Delete ${activeEnv.name}`}
                                className="size-8 text-muted-foreground hover:text-red-600 dark:hover:text-red-400"
                                onClick={() => {
                                    if (confirm(`Delete environment "${activeEnv.name}"?`)) {
                                        router.delete(`/environments/${activeEnv.id}`, {
                                            preserveScroll: true,
                                            onError: (errors) => toast.error(Object.values(errors)[0]),
                                        });
                                    }
                                }}
                            >
                                <Trash2 className="size-3.5" />
                            </Button>
                        )}
                    </div>

                    <div className="flex min-w-0 flex-1 animate-in flex-col items-stretch gap-3 duration-200 fade-in sm:flex-row sm:items-center">
                        <SearchInput
                            className="sm:grow"
                            placeholder="Search services..."
                            value={searchQuery}
                            onChange={(e) => setSearchQuery(e.target.value)}
                        />

                        <div className="flex shrink-0 items-center gap-2">
                            <FilterMenu
                                title="Service type"
                                value={typeFilter}
                                onChange={setTypeFilter}
                                options={[
                                    { value: 'all', label: 'All Types' },
                                    {
                                        value: 'app',
                                        label: 'Applications',
                                        icon: <Rocket className="size-4 text-muted-foreground" />,
                                    },
                                    {
                                        value: 'compose',
                                        label: 'Compose Stacks',
                                        icon: <DockerIcon className="size-4" />,
                                    },
                                    {
                                        value: 'database',
                                        label: 'Databases',
                                        icon: <Database className="size-4 text-muted-foreground" />,
                                    },
                                ]}
                            />
                            <FilterMenu
                                title="Status"
                                value={statusFilter}
                                onChange={setStatusFilter}
                                options={[
                                    { value: 'all', label: 'All Status' },
                                    {
                                        value: 'running',
                                        label: 'Running',
                                        icon: <span className="size-2 rounded-full bg-emerald-500" />,
                                    },
                                    {
                                        value: 'stopped',
                                        label: 'Stopped',
                                        icon: <span className="size-2 rounded-full bg-muted-foreground/50" />,
                                    },
                                ]}
                            />
                        </div>
                    </div>
                </div>

                {/* Services Grid / Empty State */}
                {envServices.length === 0 ? (
                    <div className="flex flex-col items-center justify-center rounded-xl border bg-card py-20 backdrop-blur-[2px]">
                        <Box className="mb-3 size-12 text-muted-foreground/45" />
                        <h3 className="text-sm font-bold text-foreground">No services configured</h3>
                        <p className="mt-1 text-xs text-muted-foreground">
                            Deploy an application, compose stack, or database in {activeEnv?.name || 'this environment'}
                            .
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
                        <p className="text-xs font-semibold text-muted-foreground">No services match your filters</p>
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
                                onOpenLogs={(target) => void openLogs(target as ServiceItem)}
                            />
                        ))}
                    </div>
                )}
            </div>

            {/* Create Service Sheet */}
            {createKind && (
                <CreateServiceSheet
                    key={`${createKind}-${createOpen ? 'open' : 'closed'}`}
                    open={createOpen}
                    kind={createKind}
                    project={project}
                    activeEnv={activeEnv}
                    environments={environments}
                    servers={servers}
                    vaultProviders={vaultProviders}
                    onClose={() => setCreateOpen(false)}
                />
            )}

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
            {editingService && (
                <EditServiceSheet
                    key={editingService.id}
                    service={editingService}
                    environments={environments}
                    servers={servers}
                    gitProviders={gitProviders}
                    registries={registries}
                    vaultProviders={vaultProviders}
                    onClose={() => setEditingService(null)}
                />
            )}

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
            {envVarsSheetOpen && activeEnv && (
                <EnvVariablesSheet
                    key={activeEnv.id}
                    open={envVarsSheetOpen}
                    onClose={() => setEnvVarsSheetOpen(false)}
                    activeEnv={activeEnv}
                    vaultProviders={vaultProviders}
                />
            )}

            {/* Logs Sheet */}
            <Sheet open={!!logsTarget} onOpenChange={(o) => !o && setLogsTarget(null)}>
                <SheetContent side="right" className="overflow-hidden p-0 sm:data-[side=right]:max-w-[760px]">
                    <SheetHeader className="gap-2.5 pr-14">
                        <SheetTitle className="flex items-center gap-2">
                            {logsTarget && <ServiceIcon service={logsTarget} />}
                            Container Logs — {logsTarget?.name}
                        </SheetTitle>
                        <SheetDescription>Recent docker logs fetched via SSH from the target server.</SheetDescription>
                    </SheetHeader>
                    {logsError && (
                        <div className="mx-5 mb-3 rounded-lg border border-danger-border bg-danger-bg px-3 py-2 text-xs text-danger">
                            {logsError}
                        </div>
                    )}
                    <LogViewer
                        key={logsTarget?.id}
                        logs={logsText}
                        live={logsLoading}
                        emptyText={logsLoading ? 'Fetching logs via SSH...' : 'No log output.'}
                        className="flex-1"
                        actions={
                            logsTarget && (
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="icon-sm"
                                    aria-label="Refresh logs"
                                    title="Refresh logs"
                                    onClick={() => void openLogs(logsTarget)}
                                    disabled={logsLoading}
                                >
                                    <RefreshCw className={cn('size-3.5', logsLoading && 'animate-spin')} />
                                </Button>
                            )
                        }
                    />
                </SheetContent>
            </Sheet>
        </>
    );
}

function EditServiceSheet({
    service,
    environments,
    servers,
    gitProviders,
    registries,
    vaultProviders,
    onClose,
}: {
    service: ServiceItem;
    environments: EnvironmentItem[];
    servers: ServerItem[];
    gitProviders: GitProviderItem[];
    registries: RegistryItem[];
    vaultProviders: VaultProviderItem[];
    onClose: () => void;
}) {
    const initialPlan = detectPlan(service.cpu_limit, service.memory_limit);
    const [plan, setPlan] = useState(initialPlan);
    const [customCpu, setCustomCpu] = useState(service.cpu_limit ?? '');
    const [customMem, setCustomMem] = useState(service.memory_limit ?? '');
    const [envRows, setEnvRows] = useState<EnvRow[]>(() => parseEnv(service.env_vars ?? ''));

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
        env_vars: service.env_vars ?? '',
    });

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
            env_vars: data.env_vars,
        }));
        form.patch(`/services/${service.id}`, {
            preserveScroll: true,
            onSuccess: () => onClose(),
        });
    };

    return (
        <Sheet open={true} onOpenChange={(o) => !o && onClose()}>
            <SheetContent>
                <SheetHeader>
                    <SheetTitle className="flex items-center gap-2">
                        <ServiceIcon service={service} />
                        Configure {service.name}
                    </SheetTitle>
                    <SheetDescription>
                        Update settings, resources, environment, and deployment options.
                    </SheetDescription>
                </SheetHeader>

                <form
                    id="edit-service-form"
                    onSubmit={handleSubmit}
                    className="flex-1 space-y-4 overflow-y-auto px-6 py-5"
                >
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
                                options={environments.map((ev) => ({
                                    value: String(ev.id),
                                    label: ev.name,
                                }))}
                            />
                        </WizardField>
                        <WizardField label="Server">
                            <SearchSelect
                                searchable
                                aria-label="Server"
                                searchPlaceholder="Search servers…"
                                value={form.data.server_id}
                                onValueChange={(v) => form.setData('server_id', v)}
                                options={[{ value: 'none', label: 'No server' }, ...servers.map(serverOption)]}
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
                                            { value: 'none', label: 'Default' },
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
                        <EnvRowsCard
                            rows={envRows}
                            onRowsChange={updateEnvRows}
                            fileName={`${service.name}.env`}
                            isModified={serializeEnv(envRows) !== serializeEnv(parseEnv(service.env_vars ?? ''))}
                        />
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
                    <div className="flex items-center gap-2">
                        <Button variant="outline" onClick={onClose}>
                            Cancel
                        </Button>
                        <Button type="submit" form="edit-service-form" disabled={form.processing}>
                            Save Changes
                        </Button>
                    </div>
                </SheetFooter>
            </SheetContent>
        </Sheet>
    );
}

function CreateEnvSheet({
    open,
    projectId,
    environment,
    onClose,
}: {
    open: boolean;
    projectId: number;
    environment: EnvironmentItem | null;
    onClose: () => void;
}) {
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
    const [rows, setRows] = useState<EnvRow[]>(() => parseEnv(activeEnv.env_vars ?? ''));
    const form = useForm({ env_vars: activeEnv.env_vars ?? '' });
    const isModified = serializeEnv(rows) !== serializeEnv(parseEnv(activeEnv.env_vars ?? ''));

    const handleSave = (e: FormEvent) => {
        e.preventDefault();
        if (!isModified || form.processing) return;

        form.transform(() => ({ env_vars: serializeEnv(rows) }));
        form.patch(`/environments/${activeEnv.id}/variables`, {
            preserveScroll: true,
            onSuccess: onClose,
        });
    };

    return (
        <Sheet open={open} onOpenChange={(o) => !o && onClose()}>
            <SheetContent className="gap-0 p-0 sm:data-[side=right]:w-[640px]">
                <SheetHeader className="px-5 pt-5 pb-4">
                    <SheetTitle>{activeEnv.name} Variables</SheetTitle>
                    <SheetDescription>
                        Services in {activeEnv.name} inherit these variables on deployment. Service-specific values take
                        precedence.
                    </SheetDescription>
                </SheetHeader>

                <form
                    id="env-variables-sheet-form"
                    onSubmit={handleSave}
                    className="flex min-h-0 flex-1 flex-col px-5 pt-4 pb-5"
                >
                    <div className="mb-3 flex shrink-0 items-start gap-2.5 rounded-lg bg-muted/40 p-3">
                        <Info className="mt-0.5 size-4 shrink-0 text-primary" />
                        <div className="text-xs leading-relaxed text-muted-foreground">
                            {vaultProviders.length > 0 ? (
                                <span>
                                    Reference Vault secrets using{' '}
                                    <code className="rounded border border-border/60 bg-muted/80 px-1 py-px font-mono text-[10.5px] font-medium text-foreground">
                                        {`\${{vault.${vaultProviders[0].name}.<path>:<field>}}`}
                                    </code>
                                </span>
                            ) : (
                                <span>
                                    Manage KEY=VALUE pairs, import from a{' '}
                                    <code className="rounded border border-border/60 bg-muted/80 px-1 py-px font-mono text-[10.5px] font-medium text-foreground">
                                        .env
                                    </code>{' '}
                                    file, or export/copy directly.
                                </span>
                            )}
                        </div>
                    </div>

                    <EnvRowsCard
                        rows={rows}
                        onRowsChange={setRows}
                        fileName={`${activeEnv.name}.env`}
                        isModified={isModified}
                    />
                    {form.errors.env_vars && <p className="mt-2 text-xs text-destructive">{form.errors.env_vars}</p>}
                </form>

                <SheetFooter className="px-5 py-4">
                    <Button
                        type="submit"
                        form="env-variables-sheet-form"
                        disabled={form.processing || !isModified}
                        className="h-8 px-4 text-xs"
                    >
                        {form.processing ? 'Saving…' : 'Save'}
                    </Button>
                </SheetFooter>
            </SheetContent>
        </Sheet>
    );
}
