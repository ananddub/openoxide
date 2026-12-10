import { Link, router } from '@inertiajs/react';
import { Check, ChevronDown, Code2, Container, FileArchive, Layers, Trash2, UploadCloud } from 'lucide-react';
import { type ComponentType, type DragEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { cn } from '../../lib/utils';
import { BitbucketIcon, DockerIcon, GiteaIcon, GithubIcon, GitIcon, GitlabIcon } from '../icons/BrandLogos';
import { IconLabel } from '../shared/BrandIcon';
import { FormErrors } from '../shared/FormErrors';
import { GitSourceFields } from '../shared/GitSourceFields';
import { Button } from '../ui/button';
import { SearchSelect } from '../ui/search-select';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../ui/select';
import { YamlCodeEditor } from '../YamlCodeEditor';
import { SettingsSheet, SheetField, SheetGroup } from './SettingsSheet';
import { baseUpdatePayload, type GitProviderItem, INPUT_CLS, type RegistryItem, type ServiceDetail } from './types';

type SourceOption = { id: string; label: string; icon: ComponentType<{ className?: string }>; disabled?: boolean };

const REPOSITORY_SOURCES: SourceOption[] = [
    { id: 'GITHUB', label: 'GitHub', icon: GithubIcon },
    { id: 'GITLAB', label: 'GitLab', icon: GitlabIcon },
    { id: 'GITEA', label: 'Gitea', icon: GiteaIcon },
    { id: 'BITBUCKET', label: 'Bitbucket', icon: BitbucketIcon },
    { id: 'GIT', label: 'Git', icon: GitIcon },
];

const APP_SOURCES: SourceOption[] = [
    ...REPOSITORY_SOURCES,
    { id: 'DOCKER', label: 'Docker', icon: DockerIcon },
    { id: 'DROP', label: 'Drop', icon: UploadCloud },
];

const COMPOSE_SOURCES: SourceOption[] = [...REPOSITORY_SOURCES, { id: 'RAW', label: 'Raw YML', icon: Code2 }];

const COMPOSE_TYPES: Record<string, string> = {
    'DOCKER-COMPOSE': 'Docker Compose',
    STACK: 'Docker Stack (Swarm)',
};

const composeIcon = (type: string) =>
    type === 'STACK' ? (
        <Layers className="size-4 shrink-0 text-muted-foreground" />
    ) : (
        <DockerIcon className="size-4 shrink-0" />
    );

/** A service saved without a source type takes the tile of its Git account. */
function repositorySource(service: ServiceDetail, providers: GitProviderItem[]) {
    const type = providers.find((p) => p.id === service.git_provider_id)?.provider_type.toUpperCase();
    return REPOSITORY_SOURCES.find((s) => s.id === type)?.id ?? 'GIT';
}

/** Custom Git can sign in with any account; a hosted tile only with its own. */
function accountsFor(source: string, providers: GitProviderItem[]) {
    return source === 'GIT' ? providers : providers.filter((p) => p.provider_type.toUpperCase() === source);
}

function accountAfterSwitch(source: string, providerId: string, providers: GitProviderItem[]) {
    if (source === 'DOCKER' || source === 'RAW') return providerId;
    return accountsFor(source, providers).some((p) => String(p.id) === providerId) ? providerId : '';
}

function ConnectAccountHint({ source, providers }: { source: string; providers: GitProviderItem[] }) {
    if (source === 'GIT' || accountsFor(source, providers).length > 0) return null;
    const label = REPOSITORY_SOURCES.find((s) => s.id === source)?.label;

    return (
        <p className="text-xs text-muted-foreground">
            No {label} account is connected.{' '}
            <Link href="/git-providers" className="text-foreground underline underline-offset-2">
                Connect one
            </Link>{' '}
            for private repositories, or enter a public repository URL.
        </p>
    );
}

function SourcePicker({
    options,
    value,
    onChange,
}: {
    options: SourceOption[];
    value: string;
    onChange: (id: string) => void;
}) {
    return (
        <SheetGroup title="Source">
            <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                {options.map(({ id, label, icon: Icon, disabled }) => {
                    const selected = value === id;
                    return (
                        <button
                            key={id}
                            type="button"
                            disabled={disabled}
                            onClick={() => onChange(id)}
                            aria-pressed={selected}
                            className={cn(
                                'flex cursor-pointer items-center gap-2.5 rounded-lg border px-3 py-2.5 text-sm font-medium transition-colors',
                                selected
                                    ? 'border-primary/50 bg-primary/[0.08] text-foreground'
                                    : 'border-border/60 text-muted-foreground hover:bg-muted/30 hover:text-foreground',
                                disabled && 'cursor-not-allowed border-border/40 opacity-50 hover:bg-transparent',
                            )}
                        >
                            <span aria-hidden className="flex shrink-0">
                                <Icon className="size-4" />
                            </span>
                            <span className="truncate">{label}</span>
                            {selected && <Check className="ml-auto size-3.5 shrink-0 text-primary" />}
                        </button>
                    );
                })}
            </div>
        </SheetGroup>
    );
}

function SourceSheet({
    description,
    open,
    onOpenChange,
    saving,
    onSave,
    errors,
    children,
}: {
    description: string;
    open: boolean;
    onOpenChange: (open: boolean) => void;
    saving: boolean;
    onSave: () => void;
    errors: Partial<Record<string, string>>;
    children: ReactNode;
}) {
    return (
        <SettingsSheet
            title="Source & Provider Configuration"
            description={description}
            open={open}
            onOpenChange={onOpenChange}
            contentClassName="sm:data-[side=right]:w-[820px]"
            footer={
                <Button type="button" onClick={onSave} disabled={saving} className="h-8 gap-1.5 px-4 text-xs">
                    {saving ? 'Saving…' : 'Save changes'}
                </Button>
            }
        >
            {children}
            <FormErrors errors={errors} />
        </SettingsSheet>
    );
}

function useSourceSave(service: ServiceDetail, onOpenChange: (open: boolean) => void) {
    const [saving, setSaving] = useState(false);
    const [errors, setErrors] = useState<Partial<Record<string, string>>>({});

    const upload = (data: Record<string, string | File>) => {
        setSaving(true);
        setErrors({});
        router.post(`/services/${service.id}/drop`, data, {
            forceFormData: true,
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => onOpenChange(false),
            onError: setErrors,
            onFinish: () => setSaving(false),
        });
    };

    const save = (changes: Record<string, string | number | null>) => {
        setSaving(true);
        setErrors({});
        router.patch(
            `/services/${service.id}`,
            { ...baseUpdatePayload(service), ...changes },
            {
                preserveScroll: true,
                preserveState: true,
                onSuccess: () => onOpenChange(false),
                onError: setErrors,
                onFinish: () => setSaving(false),
            },
        );
    };

    return { saving, errors, save, upload };
}

function PathField({
    label,
    value,
    onChange,
    placeholder,
}: {
    label: string;
    value: string;
    onChange: (value: string) => void;
    placeholder: string;
}) {
    return (
        <SheetField label={label}>
            <input
                value={value}
                onChange={(e) => onChange(e.target.value)}
                placeholder={placeholder}
                className={cn(INPUT_CLS, 'font-mono')}
            />
        </SheetField>
    );
}

const ARCHIVE_ACCEPT = '.zip,.tar,.tar.gz,.tgz';
const MAX_ARCHIVE_MB = 100;

const formatSize = (bytes: number) =>
    bytes >= 1024 * 1024 ? `${(bytes / (1024 * 1024)).toFixed(1)} MB` : `${Math.max(1, Math.round(bytes / 1024))} KB`;

function ArchiveDropzone({ file, onChange }: { file: File | null; onChange: (file: File | null) => void }) {
    const input = useRef<HTMLInputElement>(null);
    const [dragging, setDragging] = useState(false);

    const drop = (event: DragEvent) => {
        event.preventDefault();
        setDragging(false);
        onChange(event.dataTransfer.files[0] ?? null);
    };

    return (
        <button
            type="button"
            onClick={() => input.current?.click()}
            onDragOver={(event) => {
                event.preventDefault();
                setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={drop}
            className={cn(
                'flex w-full cursor-pointer flex-col items-center justify-center gap-1.5 rounded-lg border border-dashed px-4 py-8 text-center transition-colors',
                dragging
                    ? 'border-primary/60 bg-primary/[0.06]'
                    : 'border-border hover:border-primary/40 hover:bg-muted/30',
            )}
        >
            <UploadCloud className="size-6 text-muted-foreground" />
            <span className="text-sm font-medium">{file ? file.name : 'Drop an archive here or click to browse'}</span>
            <span className="text-xs text-muted-foreground">
                {file ? formatSize(file.size) : `.zip, .tar, .tar.gz or .tgz, up to ${MAX_ARCHIVE_MB} MB`}
            </span>
            <input
                ref={input}
                type="file"
                accept={ARCHIVE_ACCEPT}
                aria-label="Application archive"
                className="hidden"
                onChange={(event) => {
                    onChange(event.target.files?.[0] ?? null);
                    event.target.value = '';
                }}
            />
        </button>
    );
}

function DropFields({
    service,
    file,
    onFileChange,
    buildPath,
    onBuildPathChange,
}: {
    service: ServiceDetail;
    file: File | null;
    onFileChange: (file: File | null) => void;
    buildPath: string;
    onBuildPathChange: (value: string) => void;
}) {
    return (
        <SheetGroup
            title="Application archive"
            description="Upload your project as an archive. It is unpacked on the server and built with this service's build type."
        >
            <PathField
                label="Drop build path"
                value={buildPath}
                onChange={onBuildPathChange}
                placeholder="/ (the archive root)"
            />
            <SheetField label="Archive">
                <ArchiveDropzone file={file} onChange={onFileChange} />
            </SheetField>
            {file ? (
                <div className="flex items-center gap-2 text-xs text-muted-foreground">
                    <FileArchive className="size-3.5 shrink-0" />
                    <span className="truncate">
                        {file.name} ({formatSize(file.size)}) will replace the saved archive when you save.
                    </span>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        aria-label="Clear selection"
                        onClick={() => onFileChange(null)}
                    >
                        <Trash2 className="size-3.5" />
                    </Button>
                </div>
            ) : service.drop_archive_name ? (
                <div className="flex items-center gap-2 text-xs text-muted-foreground">
                    <FileArchive className="size-3.5 shrink-0" />
                    <span className="truncate">
                        Saved: {service.drop_archive_name}
                        {service.drop_archive_size ? ` (${formatSize(service.drop_archive_size)})` : ''}
                    </span>
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        aria-label="Remove saved archive"
                        onClick={() => router.delete(`/services/${service.id}/drop`, { preserveScroll: true })}
                    >
                        <Trash2 className="size-3.5" />
                    </Button>
                </div>
            ) : null}
        </SheetGroup>
    );
}

export function SourceSettingsSheet({
    service,
    gitProviders,
    registries,
    open,
    onOpenChange,
}: {
    service: ServiceDetail;
    gitProviders: GitProviderItem[];
    registries: RegistryItem[];
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const initialSource = () =>
        service.source_type || (service.image ? 'DOCKER' : repositorySource(service, gitProviders));
    const [source, setSource] = useState(initialSource);
    const [repoUrl, setRepoUrl] = useState(service.repo_url || '');
    const [branch, setBranch] = useState(service.branch || 'main');
    const [buildPath, setBuildPath] = useState(service.build_path || '/');
    const [image, setImage] = useState(service.image || '');
    const [providerId, setProviderId] = useState(String(service.git_provider_id ?? ''));
    const [registryId, setRegistryId] = useState(String(service.registry_id ?? 'none'));
    const [archive, setArchive] = useState<File | null>(null);
    const [dropBuildPath, setDropBuildPath] = useState(service.drop_build_path || '');
    const { saving, errors, save, upload } = useSourceSave(service, onOpenChange);

    useEffect(() => {
        setSource(initialSource());
        setArchive(null);
        setDropBuildPath(service.drop_build_path || '');
        setRepoUrl(service.repo_url || '');
        setBranch(service.branch || 'main');
        setBuildPath(service.build_path || '/');
        setImage(service.image || '');
        setProviderId(String(service.git_provider_id ?? ''));
        setRegistryId(String(service.registry_id ?? 'none'));
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, service.id]);

    return (
        <SourceSheet
            description="Where this application pulls its code or image from."
            open={open}
            onOpenChange={onOpenChange}
            saving={saving}
            errors={errors}
            onSave={() =>
                source === 'DROP'
                    ? upload({ drop_build_path: dropBuildPath, ...(archive ? { archive } : {}) })
                    : save({
                          source_type: source,
                          repo_url: repoUrl || null,
                          branch: branch || 'main',
                          build_path: buildPath || '/',
                          image: image || null,
                          git_provider_id: providerId ? Number(providerId) : null,
                          registry_id: registryId === 'none' ? null : Number(registryId),
                      })
            }
        >
            <SourcePicker
                options={APP_SOURCES}
                value={source}
                onChange={(id) => {
                    setSource(id);
                    setProviderId(accountAfterSwitch(id, providerId, gitProviders));
                }}
            />

            {source === 'DROP' ? (
                <DropFields
                    service={service}
                    file={archive}
                    onFileChange={setArchive}
                    buildPath={dropBuildPath}
                    onBuildPathChange={setDropBuildPath}
                />
            ) : source === 'DOCKER' ? (
                <SheetGroup
                    title="Docker image"
                    description="Deploy a prebuilt image, optionally from a private registry."
                >
                    <PathField label="Docker image" value={image} onChange={setImage} placeholder="node:16" />
                    <SheetField label="Registry">
                        <SearchSelect
                            aria-label="Registry"
                            searchPlaceholder="Search registries…"
                            value={registryId}
                            onValueChange={setRegistryId}
                            options={[
                                {
                                    value: 'none',
                                    label: 'Public / Docker Hub',
                                    icon: <DockerIcon className="size-4 shrink-0" />,
                                },
                                ...registries.map((r) => ({
                                    value: String(r.id),
                                    label: r.name,
                                    detail: r.registry_url,
                                    icon: <Container className="size-4 shrink-0 text-muted-foreground" />,
                                })),
                            ]}
                        />
                    </SheetField>
                </SheetGroup>
            ) : (
                <SheetGroup
                    title={source === 'GIT' ? 'Git repository' : 'Repository'}
                    description={
                        source === 'GIT'
                            ? 'Deploy from any Git host by clone URL.'
                            : 'Pick the repository, branch and build path.'
                    }
                >
                    <ConnectAccountHint source={source} providers={gitProviders} />
                    <GitSourceFields
                        providers={accountsFor(source, gitProviders)}
                        providerId={providerId}
                        repoUrl={repoUrl}
                        branch={branch}
                        onProviderChange={setProviderId}
                        onRepoChange={setRepoUrl}
                        onBranchChange={setBranch}
                    />
                    <PathField label="Build path" value={buildPath} onChange={setBuildPath} placeholder="/" />
                </SheetGroup>
            )}
        </SourceSheet>
    );
}

export function ComposeSourceSheet({
    service,
    gitProviders,
    open,
    onOpenChange,
}: {
    service: ServiceDetail;
    gitProviders: GitProviderItem[];
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const initialSource = () =>
        service.source_type || (service.repo_url ? repositorySource(service, gitProviders) : 'RAW');
    const [source, setSource] = useState(initialSource);
    const [composeType, setComposeType] = useState(service.compose_type || 'DOCKER-COMPOSE');
    const [composeYaml, setComposeYaml] = useState(service.compose_yaml || '');
    const [repoUrl, setRepoUrl] = useState(service.repo_url || '');
    const [branch, setBranch] = useState(service.branch || 'main');
    const [buildPath, setBuildPath] = useState(service.build_path || 'docker-compose.yml');
    const [startCommand, setStartCommand] = useState(service.start_command || '');
    const [providerId, setProviderId] = useState(String(service.git_provider_id ?? ''));
    const { saving, errors, save } = useSourceSave(service, onOpenChange);

    useEffect(() => {
        setSource(initialSource());
        setComposeType(service.compose_type || 'DOCKER-COMPOSE');
        setComposeYaml(service.compose_yaml || '');
        setRepoUrl(service.repo_url || '');
        setBranch(service.branch || 'main');
        setBuildPath(service.build_path || 'docker-compose.yml');
        setStartCommand(service.start_command || '');
        setProviderId(String(service.git_provider_id ?? ''));
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, service.id]);

    const editor = (className: string) => (
        <div className={cn('overflow-hidden rounded-lg border border-border', className)}>
            <YamlCodeEditor
                value={composeYaml}
                onChange={setComposeYaml}
                language="yaml"
                placeholder={'services:\n  app:\n    image: nginx:alpine'}
                className="h-full"
            />
        </div>
    );

    return (
        <SourceSheet
            description="Where this compose stack pulls its definition from."
            open={open}
            onOpenChange={onOpenChange}
            saving={saving}
            errors={errors}
            onSave={() =>
                save({
                    source_type: source,
                    compose_type: composeType,
                    compose_yaml: composeYaml || null,
                    repo_url: repoUrl || null,
                    branch: branch || 'main',
                    build_path: buildPath || 'docker-compose.yml',
                    start_command: startCommand || null,
                    git_provider_id: providerId ? Number(providerId) : null,
                })
            }
        >
            <SheetField
                label="Compose type"
                hint={
                    composeType === 'STACK'
                        ? 'Stack deploys are not supported yet — this service still deploys with docker compose up.'
                        : undefined
                }
            >
                <Select value={composeType} onValueChange={(v) => v && setComposeType(v)}>
                    <SelectTrigger aria-label="Compose type" className="h-9 w-full bg-card">
                        <SelectValue>
                            <IconLabel icon={composeIcon(composeType)}>
                                {COMPOSE_TYPES[composeType] ?? composeType}
                            </IconLabel>
                        </SelectValue>
                    </SelectTrigger>
                    <SelectContent>
                        {Object.entries(COMPOSE_TYPES).map(([value, label]) => (
                            <SelectItem key={value} value={value}>
                                <IconLabel icon={composeIcon(value)}>{label}</IconLabel>
                            </SelectItem>
                        ))}
                    </SelectContent>
                </Select>
            </SheetField>

            <SourcePicker
                options={COMPOSE_SOURCES}
                value={source}
                onChange={(id) => {
                    setSource(id);
                    setProviderId(accountAfterSwitch(id, providerId, gitProviders));
                }}
            />

            {source === 'RAW' ? (
                <SheetGroup
                    title="Compose file"
                    description="Paste the full definition used to build this stack."
                    className="min-h-0 flex-1"
                >
                    {editor('min-h-[280px] flex-1')}
                    <SheetField label="Command override" hint="Optional — replaces the default deploy command.">
                        <input
                            value={startCommand}
                            onChange={(e) => setStartCommand(e.target.value)}
                            placeholder="docker compose up -d --build"
                            className={cn(INPUT_CLS, 'font-mono')}
                        />
                    </SheetField>
                </SheetGroup>
            ) : (
                <SheetGroup
                    title={source === 'GIT' ? 'Git repository' : 'Repository'}
                    description={
                        source === 'GIT'
                            ? 'Deploy a compose file from any Git host by URL.'
                            : 'Pick the repository, branch and compose file path.'
                    }
                >
                    <ConnectAccountHint source={source} providers={gitProviders} />
                    <GitSourceFields
                        providers={accountsFor(source, gitProviders)}
                        providerId={providerId}
                        repoUrl={repoUrl}
                        branch={branch}
                        onProviderChange={setProviderId}
                        onRepoChange={setRepoUrl}
                        onBranchChange={setBranch}
                    />
                    <PathField
                        label="Compose file path"
                        value={buildPath}
                        onChange={setBuildPath}
                        placeholder="docker-compose.yml"
                    />
                    <details className="group border-t border-border pt-4">
                        <summary className="flex cursor-pointer items-center gap-2 py-1 text-xs font-semibold text-muted-foreground select-none hover:text-foreground">
                            <ChevronDown className="size-3.5 -rotate-90 transition-transform duration-200 group-open:rotate-0" />
                            <Code2 className="size-3.5 text-primary" />
                            <span>Paste compose YAML to preview the dependency graph</span>
                        </summary>
                        <div className="pt-3">{editor('h-[220px]')}</div>
                    </details>
                </SheetGroup>
            )}
        </SourceSheet>
    );
}
