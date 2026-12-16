import { Link, router, usePage } from '@inertiajs/react';
import { Check, Code2, Copy, FileArchive, FileText, Maximize2, Minimize2, Trash2, UploadCloud } from 'lucide-react';
import { type ComponentType, type DragEvent, type ReactNode, useEffect, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { cn } from '../../lib/utils';
import { BitbucketIcon, DockerIcon, GiteaIcon, GithubIcon, GitIcon, GitlabIcon } from '../icons/BrandLogos';
import { FormErrors } from '../shared/FormErrors';
import { GitSourceFields, type SshKeyItem } from '../shared/GitSourceFields';
import { Button, buttonVariants } from '../ui/button';
import { SearchSelect } from '../ui/search-select';
import { YamlCodeEditor } from '../lazy';
import { BuildFields, useBuildForm } from './BuildFields';
import { SettingsSheet, SheetField } from './SettingsSheet';
import { baseUpdatePayload, type GitProviderItem, INPUT_CLS, type RegistryItem, type ServiceDetail } from './types';
import { registryOption } from '../shared/ResourceIcons';

type SourceOption = {
    id: string;
    label: string;
    icon: ComponentType<{ className?: string }>;
    accent: string;
    disabled?: boolean;
};

const REPOSITORY_SOURCES: SourceOption[] = [
    { id: 'GITHUB', label: 'GitHub', icon: GithubIcon, accent: '#8b949e' },
    { id: 'GITLAB', label: 'GitLab', icon: GitlabIcon, accent: '#fc6d26' },
    { id: 'GITEA', label: 'Gitea', icon: GiteaIcon, accent: '#609926' },
    {
        id: 'BITBUCKET',
        label: 'Bitbucket',
        icon: BitbucketIcon,
        accent: '#2684ff',
    },
    { id: 'GIT', label: 'Git', icon: GitIcon, accent: '#f05032' },
];

const APP_SOURCES: SourceOption[] = [
    ...REPOSITORY_SOURCES,
    { id: 'DOCKER', label: 'Docker', icon: DockerIcon, accent: '#0ea5e9' },
    { id: 'DROP', label: 'Drop', icon: UploadCloud, accent: '#8b5cf6' },
];

const COMPOSE_SOURCES: SourceOption[] = [
    ...REPOSITORY_SOURCES,
    { id: 'RAW', label: 'Raw YML', icon: Code2, accent: '#f59e0b' },
];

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

/** A hosted tile (GitHub, GitLab, …) cannot be saved until one of its accounts is registered. */
function needsAccount(source: string, providers: GitProviderItem[]) {
    return (
        REPOSITORY_SOURCES.some((s) => s.id === source) &&
        source !== 'GIT' &&
        accountsFor(source, providers).length === 0
    );
}

function ConnectAccountCallout({ source }: { source: string }) {
    const option = REPOSITORY_SOURCES.find((s) => s.id === source);
    const label = option?.label;
    const Icon = option?.icon ?? GitIcon;

    return (
        <div role="status" className="flex flex-col items-center justify-center gap-3 py-6 text-center">
            <div className="flex size-10 items-center justify-center rounded-xl border border-border/60 bg-muted/50">
                <Icon className="size-5 text-muted-foreground" />
            </div>
            <div className="space-y-1">
                <p className="text-sm font-medium text-foreground">No {label} account connected</p>
                <p className="text-xs text-muted-foreground">
                    Connect a {label} account to pick repositories and branches.
                </p>
            </div>
            <Link href="/git-providers" className={buttonVariants({ size: 'sm' })}>
                Connect {label} →
            </Link>
        </div>
    );
}

function useSshKeys() {
    return usePage<{ sshKeys?: SshKeyItem[] }>().props.sshKeys ?? [];
}

function SourceGroup({
    options,
    value,
    onChange,
    fill = false,
    children,
}: {
    options: SourceOption[];
    value: string;
    onChange: (id: string) => void;
    fill?: boolean;
    children: ReactNode;
}) {
    return (
        <section className={cn('flex flex-col gap-4', fill && 'min-h-0 flex-1')}>
            <SheetField label="Source">
                <SearchSelect
                    aria-label="Source"
                    value={value}
                    onValueChange={onChange}
                    options={options.map(({ id, label, icon: Icon }) => ({
                        value: id,
                        label,
                        icon: <Icon className="size-4 shrink-0" />,
                    }))}
                />
            </SheetField>
            {children}
        </section>
    );
}

function ComposeEditor({
    value,
    onChange,
    fileName,
    height,
}: {
    value: string;
    onChange: (value: string) => void;
    fileName: string;
    height?: string;
}) {
    const [expanded, setExpanded] = useState(false);
    const [copied, setCopied] = useState(false);

    useEffect(() => {
        if (!expanded) return;
        const onKey = (e: KeyboardEvent) => {
            if (e.key !== 'Escape') return;
            e.stopPropagation();
            setExpanded(false);
        };
        window.addEventListener('keydown', onKey, true);
        return () => window.removeEventListener('keydown', onKey, true);
    }, [expanded]);

    const copy = async () => {
        await navigator.clipboard?.writeText(value);
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1500);
    };

    const lines = value ? value.split('\n').length : 0;
    const buttonCls =
        'inline-flex h-6 cursor-pointer items-center justify-center gap-1 rounded px-1.5 text-[11px] text-muted-foreground transition-colors outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50';

    const header = (
        <div className="flex items-center gap-2 border-b border-border/60 bg-muted/40 py-1.5 pr-2 pl-3">
            <FileText className="size-3.5 shrink-0 text-primary" />
            <span className="truncate font-mono text-xs font-medium text-foreground">{fileName}</span>
            <span className="text-[11px] text-muted-foreground tabular-nums">
                {lines} {lines === 1 ? 'line' : 'lines'}
            </span>
            <div className="ml-auto flex items-center gap-0.5">
                <button type="button" onClick={copy} className={buttonCls}>
                    {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
                    {copied ? 'Copied' : 'Copy'}
                </button>
                <button
                    type="button"
                    aria-label={expanded ? 'Close (Esc)' : 'Expand'}
                    title={expanded ? 'Close (Esc)' : 'Expand'}
                    onClick={() => setExpanded(!expanded)}
                    className={cn(buttonCls, 'w-6 px-0')}
                >
                    {expanded ? <Minimize2 className="size-3.5" /> : <Maximize2 className="size-3.5" />}
                </button>
            </div>
        </div>
    );

    const editor = (className: string) => (
        <YamlCodeEditor
            value={value}
            onChange={onChange}
            language="yaml"
            placeholder={'services:\n  app:\n    image: nginx:alpine'}
            className={className}
        />
    );

    if (expanded)
        return createPortal(
            <div
                role="dialog"
                aria-modal="true"
                aria-label="Compose file"
                className="fixed inset-2 z-[100] flex flex-col overflow-hidden rounded-xl border border-border bg-background shadow-2xl sm:inset-6"
            >
                {header}
                <div className="min-h-0 flex-1 overflow-auto">
                    {editor('h-full min-h-full rounded-none border-0 bg-card')}
                </div>
            </div>,
            document.body,
        );

    return (
        <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-lg border border-border bg-card">
            {header}
            {editor(cn('min-h-[240px] flex-1 rounded-none border-0 bg-card', height))}
        </div>
    );
}

function SourceSheet({
    description,
    open,
    onOpenChange,
    saving,
    onSave,
    saveDisabled = false,
    errors,
    children,
}: {
    description: string;
    open: boolean;
    onOpenChange: (open: boolean) => void;
    saving: boolean;
    onSave: () => void;
    saveDisabled?: boolean;
    errors: Partial<Record<string, string>>;
    children: ReactNode;
}) {
    return (
        <SettingsSheet
            title="Source & Provider Configuration"
            description={description}
            open={open}
            onOpenChange={onOpenChange}
            footer={
                <Button
                    type="button"
                    onClick={onSave}
                    disabled={saving || saveDisabled}
                    className="h-8 gap-1.5 px-4 text-xs"
                >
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

    // The archive upload has no build fields, so they follow in a second request once it is stored.
    const upload = (
        data: Record<string, string | File>,
        build: Record<string, string | number | boolean | null> = {},
    ) => {
        setSaving(true);
        setErrors({});
        router.post(`/services/${service.id}/drop`, data, {
            forceFormData: true,
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => {
                if (Object.keys(build).length === 0) {
                    onOpenChange(false);
                    return;
                }
                router.patch(
                    `/services/${service.id}`,
                    { ...baseUpdatePayload(service), ...build },
                    {
                        preserveScroll: true,
                        preserveState: true,
                        onSuccess: () => onOpenChange(false),
                        onError: setErrors,
                        onFinish: () => setSaving(false),
                    },
                );
            },
            onError: (errors) => {
                setErrors(errors);
                setSaving(false);
            },
        });
    };

    const save = (changes: Record<string, string | number | boolean | null>) => {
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
                'flex w-full cursor-pointer flex-col items-center justify-center gap-1.5 rounded-lg border border-dashed px-4 py-6 text-center transition-colors',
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
        <>
            <SheetField label="Archive">
                <ArchiveDropzone file={file} onChange={onFileChange} />
            </SheetField>
            <PathField
                label="Build path"
                value={buildPath}
                onChange={onBuildPathChange}
                placeholder="/ (the archive root)"
            />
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
                        onClick={() =>
                            router.delete(`/services/${service.id}/drop`, {
                                preserveScroll: true,
                            })
                        }
                    >
                        <Trash2 className="size-3.5" />
                    </Button>
                </div>
            ) : null}
        </>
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
    const [sshKeyId, setSshKeyId] = useState(String(service.ssh_key_id ?? ''));
    const sshKeys = useSshKeys();
    const [registryId, setRegistryId] = useState(String(service.registry_id ?? 'none'));
    const [archive, setArchive] = useState<File | null>(null);
    const [dropBuildPath, setDropBuildPath] = useState(service.drop_build_path || '');
    const build = useBuildForm(service, open);
    const { saving, errors, save, upload } = useSourceSave(service, onOpenChange);
    const withBuild = source !== 'DOCKER' && !needsAccount(source, gitProviders);

    useEffect(() => {
        setSource(initialSource());
        setArchive(null);
        setDropBuildPath(service.drop_build_path || '');
        setRepoUrl(service.repo_url || '');
        setBranch(service.branch || 'main');
        setBuildPath(service.build_path || '/');
        setImage(service.image || '');
        setProviderId(String(service.git_provider_id ?? ''));
        setSshKeyId(String(service.ssh_key_id ?? ''));
        setRegistryId(String(service.registry_id ?? 'none'));
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, service.id]);

    return (
        <SourceSheet
            description="Where the code comes from and how it is built."
            open={open}
            onOpenChange={onOpenChange}
            saving={saving}
            errors={errors}
            saveDisabled={needsAccount(source, gitProviders)}
            onSave={() => {
                const buildChanges = withBuild ? build.payload() : {};
                if (source === 'DROP') {
                    upload({ drop_build_path: dropBuildPath, ...(archive ? { archive } : {}) }, buildChanges);
                    return;
                }
                save({
                    source_type: source,
                    repo_url: repoUrl || null,
                    branch: branch || 'main',
                    build_path: buildPath || '/',
                    image: image || null,
                    git_provider_id: source === 'GIT' ? null : providerId ? Number(providerId) : null,
                    ssh_key_id: source === 'GIT' && sshKeyId ? Number(sshKeyId) : null,
                    registry_id: registryId === 'none' ? null : Number(registryId),
                    ...buildChanges,
                });
            }}
        >
            <SourceGroup
                options={APP_SOURCES}
                value={source}
                onChange={(id) => {
                    setSource(id);
                    setProviderId(accountAfterSwitch(id, providerId, gitProviders));
                }}
            >
                {source === 'DROP' ? (
                    <DropFields
                        service={service}
                        file={archive}
                        onFileChange={setArchive}
                        buildPath={dropBuildPath}
                        onBuildPathChange={setDropBuildPath}
                    />
                ) : source === 'DOCKER' ? (
                    <>
                        <PathField label="Image" value={image} onChange={setImage} placeholder="node:22" />
                        <SheetField label="Registry">
                            <SearchSelect
                                searchable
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
                                    ...registries.map(registryOption),
                                ]}
                            />
                        </SheetField>
                    </>
                ) : needsAccount(source, gitProviders) ? (
                    <ConnectAccountCallout source={source} />
                ) : (
                    <>
                        <GitSourceFields
                            providers={accountsFor(source, gitProviders)}
                            providerId={providerId}
                            repoUrl={repoUrl}
                            branch={branch}
                            onProviderChange={setProviderId}
                            onRepoChange={setRepoUrl}
                            onBranchChange={setBranch}
                            {...(source === 'GIT' ? { sshKeys, sshKeyId, onSshKeyChange: setSshKeyId } : {})}
                        />
                        <PathField label="Build path" value={buildPath} onChange={setBuildPath} placeholder="/" />
                    </>
                )}
            </SourceGroup>
            {withBuild && <BuildFields form={build} />}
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
    const [composeYaml, setComposeYaml] = useState(service.compose_yaml || '');
    const [repoUrl, setRepoUrl] = useState(service.repo_url || '');
    const [branch, setBranch] = useState(service.branch || 'main');
    const [buildPath, setBuildPath] = useState(service.build_path || 'docker-compose.yml');
    const [startCommand, setStartCommand] = useState(service.start_command || '');
    const [providerId, setProviderId] = useState(String(service.git_provider_id ?? ''));
    const [sshKeyId, setSshKeyId] = useState(String(service.ssh_key_id ?? ''));
    const sshKeys = useSshKeys();
    const { saving, errors, save } = useSourceSave(service, onOpenChange);

    useEffect(() => {
        setSource(initialSource());
        setComposeYaml(service.compose_yaml || '');
        setRepoUrl(service.repo_url || '');
        setBranch(service.branch || 'main');
        setBuildPath(service.build_path || 'docker-compose.yml');
        setStartCommand(service.start_command || '');
        setProviderId(String(service.git_provider_id ?? ''));
        setSshKeyId(String(service.ssh_key_id ?? ''));
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, service.id]);

    return (
        <SourceSheet
            description="Where this compose stack pulls its definition from."
            open={open}
            onOpenChange={onOpenChange}
            saving={saving}
            errors={errors}
            saveDisabled={needsAccount(source, gitProviders)}
            onSave={() =>
                save({
                    source_type: source,
                    compose_yaml: composeYaml || null,
                    repo_url: repoUrl || null,
                    branch: branch || 'main',
                    build_path: buildPath || 'docker-compose.yml',
                    start_command: startCommand || null,
                    git_provider_id: source === 'GIT' ? null : providerId ? Number(providerId) : null,
                    ssh_key_id: source === 'GIT' && sshKeyId ? Number(sshKeyId) : null,
                })
            }
        >
            <SourceGroup
                options={COMPOSE_SOURCES}
                value={source}
                fill={source === 'RAW'}
                onChange={(id) => {
                    setSource(id);
                    setProviderId(accountAfterSwitch(id, providerId, gitProviders));
                }}
            >
                {source === 'RAW' ? (
                    <>
                        <ComposeEditor value={composeYaml} onChange={setComposeYaml} fileName="docker-compose.yml" />
                        <SheetField label="Deploy command" className="shrink-0">
                            <input
                                value={startCommand}
                                onChange={(e) => setStartCommand(e.target.value)}
                                placeholder="Optional — docker compose up -d --build"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    </>
                ) : needsAccount(source, gitProviders) ? (
                    <ConnectAccountCallout source={source} />
                ) : (
                    <>
                        <GitSourceFields
                            providers={accountsFor(source, gitProviders)}
                            providerId={providerId}
                            repoUrl={repoUrl}
                            branch={branch}
                            onProviderChange={setProviderId}
                            onRepoChange={setRepoUrl}
                            onBranchChange={setBranch}
                            {...(source === 'GIT' ? { sshKeys, sshKeyId, onSshKeyChange: setSshKeyId } : {})}
                        />
                        <PathField
                            label="Compose file path"
                            value={buildPath}
                            onChange={setBuildPath}
                            placeholder="docker-compose.yml"
                        />
                    </>
                )}
            </SourceGroup>
        </SourceSheet>
    );
}
