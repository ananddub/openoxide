import { router } from '@inertiajs/react';
import { Check, Copy, Eye, EyeOff, Info, RefreshCw } from 'lucide-react';
import { useEffect, useState } from 'react';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { Button } from '../ui/button';
import { BrandIcon } from '../shared/BrandIcon';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect } from '../ui/search-select';
import { FRAMEWORK_PRESETS, frameworkPreset } from './frameworkPresets';

// Preset picker is hidden for now; flip to true to re-enable.
const SHOW_FRAMEWORK_PRESETS = false;
import { SettingsSheet, SheetField, SheetGroup, SheetNote } from './SettingsSheet';
import { baseUpdatePayload, INPUT_CLS, type ServerItem, type ServiceDetail } from './types';
import { copyText } from '../../lib/clipboard';
import { databaseConnection } from '../../lib/databaseUrl';

const BUILD_TYPES = [
    { id: 'NIXPACKS', label: 'Nixpacks' },
    { id: 'RAILPACK', label: 'Railpack', isNew: true },
    { id: 'DOCKERFILE', label: 'Dockerfile' },
    { id: 'HEROKU', label: 'Heroku' },
    { id: 'PAKETO', label: 'Paketo' },
    { id: 'STATIC', label: 'Static' },
] as const;

export function BuildSettingsSheet({
    service,
    open,
    onOpenChange,
}: {
    service: ServiceDetail;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const [buildType, setBuildType] = useState(service.build_type || 'DOCKERFILE');
    const [dockerfilePath, setDockerfilePath] = useState(service.dockerfile_path || 'Dockerfile');
    const [dockerContextPath, setDockerContextPath] = useState(service.docker_context_path || '.');
    const [dockerBuildStage, setDockerBuildStage] = useState(service.docker_build_stage || '');
    const [railpackVersion, setRailpackVersion] = useState(service.railpack_version || '0.15.4');
    const [herokuVersion, setHerokuVersion] = useState(service.heroku_version || '24');
    const [publishDirectory, setPublishDirectory] = useState(service.publish_directory || '');
    const [isStaticSpa, setIsStaticSpa] = useState(service.is_static_spa);
    const [buildCommand, setBuildCommand] = useState(service.build_command || '');
    const [installCommand, setInstallCommand] = useState(service.install_command || '');
    const [startCommand, setStartCommand] = useState(service.start_command || '');
    const [port, setPort] = useState(String(service.port || 3000));
    const [framework, setFramework] = useState('');
    const [saving, setSaving] = useState(false);

    useEffect(() => {
        setBuildType(service.build_type || 'DOCKERFILE');
        setDockerfilePath(service.dockerfile_path || 'Dockerfile');
        setDockerContextPath(service.docker_context_path || '.');
        setDockerBuildStage(service.docker_build_stage || '');
        setRailpackVersion(service.railpack_version || '0.15.4');
        setHerokuVersion(service.heroku_version || '24');
        setPublishDirectory(service.publish_directory || '');
        setIsStaticSpa(service.is_static_spa);
        setBuildCommand(service.build_command || '');
        setInstallCommand(service.install_command || '');
        setStartCommand(service.start_command || '');
        setPort(String(service.port || 3000));
        setFramework('');
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, service.id]);

    const detected = frameworkPreset(service.detected_framework);

    // Fills every field from the preset; each stays editable afterwards.
    const applyPreset = (id: string) => {
        const preset = frameworkPreset(id);
        if (!preset) return;
        setFramework(id);
        setBuildType(preset.builder);
        setInstallCommand(preset.install_command);
        setBuildCommand(preset.build_command);
        setStartCommand(preset.start_command);
        setPublishDirectory(preset.publish_directory);
        setPort(String(preset.port));
        if (preset.builder === 'DOCKERFILE') {
            setDockerfilePath((current) => current || 'Dockerfile');
        }
    };

    const handleSave = () => {
        setSaving(true);
        router.patch(
            `/services/${service.id}`,
            {
                ...baseUpdatePayload(service),
                build_type: buildType,
                dockerfile_path: dockerfilePath || null,
                docker_context_path: dockerContextPath || null,
                docker_build_stage: dockerBuildStage || null,
                railpack_version: buildType === 'RAILPACK' ? railpackVersion || null : service.railpack_version,
                heroku_version: buildType === 'HEROKU' ? herokuVersion || null : service.heroku_version,
                publish_directory: publishDirectory || null,
                is_static_spa: isStaticSpa,
                install_command: installCommand || null,
                build_command: buildCommand || null,
                start_command: startCommand || null,
                port: Number(port) > 0 ? Number(port) : service.port,
            },
            {
                preserveScroll: true,
                onSuccess: () => onOpenChange(false),
                onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to save build settings'),
                onFinish: () => setSaving(false),
            },
        );
    };

    return (
        <SettingsSheet
            title="Build Configuration"
            description="The builder that turns your code into an image, and its options."
            open={open}
            onOpenChange={onOpenChange}
            footer={
                <Button type="button" onClick={handleSave} disabled={saving} className="h-8 gap-1.5 px-4 text-xs">
                    {saving ? 'Saving…' : 'Save changes'}
                </Button>
            }
        >
            {SHOW_FRAMEWORK_PRESETS && (
                <SheetGroup
                    title="Framework / Stack"
                    description="Pick a preset to fill in the builder, commands and port. Every field stays editable."
                >
                    <SearchSelect
                        searchable={false}
                        aria-label="Framework or stack"
                        placeholder="Choose a framework…"
                        searchPlaceholder="Search frameworks…"
                        value={framework}
                        onValueChange={applyPreset}
                        options={FRAMEWORK_PRESETS.map((preset) => ({
                            value: preset.id,
                            label: preset.label,
                            detail: preset.detail,
                            icon: <BrandIcon brand={preset.brand} />,
                        }))}
                    />
                    {detected && framework !== detected.id && (
                        <SheetNote icon={<Info className="size-4" />}>
                            Detected {detected.label} in your archive.{' '}
                            <button
                                type="button"
                                onClick={() => applyPreset(detected.id)}
                                className="cursor-pointer font-medium text-primary hover:underline"
                            >
                                Apply preset
                            </button>
                        </SheetNote>
                    )}
                </SheetGroup>
            )}

            <SheetGroup title="Build type" description="Pick the builder that turns your repository into an image.">
                <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                    {BUILD_TYPES.map((bt) => {
                        const selected = buildType === bt.id;
                        return (
                            <button
                                key={bt.id}
                                type="button"
                                onClick={() => setBuildType(bt.id)}
                                aria-pressed={selected}
                                className={cn(
                                    'flex cursor-pointer items-center gap-2 rounded-lg border px-3 py-2.5 text-sm font-medium transition-colors',
                                    selected
                                        ? 'border-primary/50 bg-primary/[0.08] text-foreground'
                                        : 'border-border/60 text-muted-foreground hover:bg-muted/30 hover:text-foreground',
                                )}
                            >
                                <span className="truncate">{bt.label}</span>
                                {'isNew' in bt && bt.isNew && (
                                    <span className="shrink-0 rounded bg-primary/10 px-1.5 py-0.5 text-[9px] leading-none font-semibold text-primary">
                                        New
                                    </span>
                                )}
                                {selected && <Check className="ml-auto size-3.5 shrink-0 text-primary" />}
                            </button>
                        );
                    })}
                </div>
                <SheetNote icon={<Info className="size-4" />}>
                    Builders can consume significant memory and CPU resources (recommended: 4+ GB RAM and 2+ CPU cores).
                </SheetNote>
            </SheetGroup>

            <SheetGroup
                title="Builder options"
                description="Settings for the selected builder — leave blank for defaults."
            >
                <div className="flex flex-col gap-4">
                    {buildType === 'NIXPACKS' && (
                        <SheetField label="Install command" hint="Optional — replaces the detected install step.">
                            <input
                                value={installCommand}
                                onChange={(e) => setInstallCommand(e.target.value)}
                                placeholder="npm install"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                    {(buildType === 'NIXPACKS' || buildType === 'RAILPACK') && (
                        <SheetField
                            label="Build command"
                            hint="Optional — replaces the command the builder would detect."
                        >
                            <input
                                value={buildCommand}
                                onChange={(e) => setBuildCommand(e.target.value)}
                                placeholder="npm run build"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                    {buildType !== 'STATIC' && buildType !== 'PAKETO' && (
                        <SheetField label="Start command" hint="Optional — replaces the command the image would run.">
                            <input
                                value={startCommand}
                                onChange={(e) => setStartCommand(e.target.value)}
                                placeholder="npm start"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                    {buildType === 'PAKETO' && (
                        <p className="text-xs text-muted-foreground">Paketo detects everything from the repository.</p>
                    )}
                    {buildType === 'DOCKERFILE' && (
                        <>
                            <SheetField label="Dockerfile path">
                                <input
                                    value={dockerfilePath}
                                    onChange={(e) => setDockerfilePath(e.target.value)}
                                    placeholder="Dockerfile"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                            <SheetField label="Docker context path">
                                <input
                                    value={dockerContextPath}
                                    onChange={(e) => setDockerContextPath(e.target.value)}
                                    placeholder="."
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                            <SheetField label="Target build stage">
                                <input
                                    value={dockerBuildStage}
                                    onChange={(e) => setDockerBuildStage(e.target.value)}
                                    placeholder="production"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                        </>
                    )}
                    {buildType === 'RAILPACK' && (
                        <SheetField label="Railpack version">
                            <input
                                value={railpackVersion}
                                onChange={(e) => setRailpackVersion(e.target.value)}
                                placeholder="0.15.4"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                    {buildType === 'HEROKU' && (
                        <SheetField label="Heroku stack version">
                            <input
                                value={herokuVersion}
                                onChange={(e) => setHerokuVersion(e.target.value)}
                                placeholder="24"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                    {buildType === 'STATIC' && (
                        <>
                            <SheetField label="Publish directory">
                                <input
                                    value={publishDirectory}
                                    onChange={(e) => setPublishDirectory(e.target.value)}
                                    placeholder="dist"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                            <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                                <Checkbox checked={isStaticSpa} onCheckedChange={(c) => setIsStaticSpa(Boolean(c))} />
                                Single-page application (SPA fallback to index.html)
                            </label>
                        </>
                    )}
                    {buildType !== 'STATIC' && (
                        <SheetField label="Port" hint="The port your app listens on inside the container.">
                            <input
                                type="number"
                                min={1}
                                max={65535}
                                value={port}
                                onChange={(e) => setPort(e.target.value)}
                                placeholder="3000"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                </div>
            </SheetGroup>
        </SettingsSheet>
    );
}

function ReadonlyCredential({ label, value }: { label: string; value: string }) {
    const [copied, setCopied] = useState(false);
    const copy = async () => {
        if (!(await copyText(value))) return;
        setCopied(true);
        toast.success(`${label} copied`);
        setTimeout(() => setCopied(false), 1500);
    };
    return (
        <div className="flex flex-col gap-1">
            <span className="text-[11px] font-medium text-muted-foreground">{label}</span>
            <div className="flex items-center justify-between gap-2 rounded-lg border border-border bg-card px-3 py-2 font-mono text-xs text-foreground">
                <span className="truncate">{value}</span>
                <button type="button" onClick={copy} className="shrink-0 text-muted-foreground hover:text-foreground">
                    {copied ? (
                        <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                    ) : (
                        <Copy className="size-3.5" />
                    )}
                </button>
            </div>
        </div>
    );
}

export function SecretCredential({ label, value }: { label: string; value: string }) {
    const [show, setShow] = useState(false);
    const [copied, setCopied] = useState(false);
    const copy = async () => {
        if (!(await copyText(value))) return;
        setCopied(true);
        toast.success(`${label} copied`);
        setTimeout(() => setCopied(false), 1500);
    };
    return (
        <div className="flex flex-col gap-1 md:col-span-2">
            <span className="text-[11px] font-medium text-muted-foreground">{label}</span>
            <div className="flex items-center justify-between gap-2 rounded-lg border border-border bg-card px-3 py-2 font-mono text-xs text-foreground">
                <span className="truncate">{show ? value : '••••••••••••••••••••••••••••••'}</span>
                <div className="flex shrink-0 items-center gap-1.5">
                    <button
                        type="button"
                        onClick={() => setShow((s) => !s)}
                        className="text-muted-foreground hover:text-foreground"
                        aria-label={show ? 'Hide secret' : 'Show secret'}
                    >
                        {show ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                    </button>
                    <button
                        type="button"
                        onClick={copy}
                        className="text-muted-foreground hover:text-foreground"
                        aria-label="Copy"
                    >
                        {copied ? (
                            <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                        ) : (
                            <Copy className="size-3.5" />
                        )}
                    </button>
                </div>
            </div>
        </div>
    );
}

export function DatabaseCredentialsSheet({
    service,
    servers,
    open,
    onOpenChange,
}: {
    service: ServiceDetail;
    servers: ServerItem[];
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const {
        isRedis,
        isLibsql,
        user: dbUser,
        name: dbName,
        internalHost,
        internalPort,
        internalUrl,
        externalHost,
        externalUrl,
    } = databaseConnection(service, servers);

    const [extPort, setExtPort] = useState(service.external_port ? String(service.external_port) : '');
    const [newPassword, setNewPassword] = useState(service.db_password || '');
    const [saving, setSaving] = useState(false);

    useEffect(() => {
        setExtPort(service.external_port ? String(service.external_port) : '');
        setNewPassword(service.db_password || '');
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, service.id]);

    const saveCredentials = () => {
        setSaving(true);
        router.patch(
            `/services/${service.id}`,
            {
                ...baseUpdatePayload(service),
                db_password: newPassword || null,
                external_port: extPort.trim() ? Number(extPort.trim()) : null,
            },
            {
                preserveScroll: true,
                onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to update database credentials'),
                onFinish: () => setSaving(false),
            },
        );
    };

    return (
        <SettingsSheet
            title="Credentials"
            description="How apps and the internet reach this database."
            open={open}
            onOpenChange={onOpenChange}
            footer={
                <Button type="button" onClick={saveCredentials} disabled={saving} className="h-8 gap-1.5 px-4 text-xs">
                    {saving && <RefreshCw className="size-3.5 animate-spin" />}
                    Save changes
                </Button>
            }
        >
            <SheetGroup title="Internal" description="Credentials apps on the private network use to connect.">
                <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                    <ReadonlyCredential label="User" value={dbUser || 'default'} />
                    {!isRedis && !isLibsql && <ReadonlyCredential label="Database Name" value={dbName} />}
                    <ReadonlyCredential label="Internal Port (Container)" value={String(internalPort)} />
                    <ReadonlyCredential label="Internal Host" value={internalHost} />
                    <SheetField label="Password" className="md:col-span-2">
                        <input
                            type="password"
                            value={newPassword}
                            onChange={(e) => setNewPassword(e.target.value)}
                            placeholder="Enter database password"
                            className={cn(INPUT_CLS, 'font-mono')}
                        />
                    </SheetField>
                    <SecretCredential label="Internal Connection URL" value={internalUrl} />
                </div>
            </SheetGroup>

            <SheetGroup title="External" description="Optionally expose the database on a public port.">
                <div className="grid grid-cols-1 gap-4 md:grid-cols-2">
                    <SheetField label="External Port (Public)" hint="Leave empty to keep internal only.">
                        <input
                            type="number"
                            value={extPort}
                            onChange={(e) => setExtPort(e.target.value)}
                            placeholder={String(internalPort)}
                            className={cn(INPUT_CLS, 'font-mono')}
                        />
                    </SheetField>
                    <ReadonlyCredential label="External Host" value={externalHost ?? 'No server'} />
                    {externalUrl && <SecretCredential label="External Connection URL" value={externalUrl} />}
                </div>
            </SheetGroup>
        </SettingsSheet>
    );
}
