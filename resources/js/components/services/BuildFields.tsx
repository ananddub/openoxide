import { Boxes, ChevronRight, Cloud, Globe, Package, TrainFront } from 'lucide-react';
import { type ComponentType, useEffect, useState } from 'react';
import { cn } from '../../lib/utils';
import { DockerIcon } from '../icons/BrandLogos';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect } from '../ui/search-select';
import { SheetField } from './SettingsSheet';
import { INPUT_CLS, type ServiceDetail } from './types';

type BuilderOption = {
    id: string;
    label: string;
    icon: ComponentType<{ className?: string }>;
    accent: string;
};

const BUILD_TYPES: BuilderOption[] = [
    { id: 'NIXPACKS', label: 'Nixpacks', icon: Package, accent: '#7ebae4' },
    { id: 'RAILPACK', label: 'Railpack', icon: TrainFront, accent: '#a855f7' },
    {
        id: 'DOCKERFILE',
        label: 'Dockerfile',
        icon: DockerIcon,
        accent: '#2496ed',
    },
    { id: 'HEROKU', label: 'Heroku', icon: Cloud, accent: '#8a63d2' },
    { id: 'PAKETO', label: 'Paketo', icon: Boxes, accent: '#10b981' },
    { id: 'STATIC', label: 'Static', icon: Globe, accent: '#f59e0b' },
];

/** Build settings of an application, shared by the source sheet and the standalone build sheet. */
export function useBuildForm(service: ServiceDetail, open: boolean) {
    const initial = () => ({
        buildType: service.build_type || 'RAILPACK',
        dockerfilePath: service.dockerfile_path || 'Dockerfile',
        dockerContextPath: service.docker_context_path || '.',
        dockerBuildStage: service.docker_build_stage || '',
        railpackVersion: service.railpack_version || '0.15.4',
        herokuVersion: service.heroku_version || '24',
        publishDirectory: service.publish_directory || '',
        isStaticSpa: service.is_static_spa,
        buildCommand: service.build_command || '',
        installCommand: service.install_command || '',
        startCommand: service.start_command || '',
        port: String(service.port || 3000),
    });
    const [values, setValues] = useState(initial);

    useEffect(() => {
        setValues(initial());
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, service.id]);

    const set = <K extends keyof typeof values>(key: K, value: (typeof values)[K]) =>
        setValues((current) => ({ ...current, [key]: value }));

    const payload = () => ({
        build_type: values.buildType,
        dockerfile_path: values.dockerfilePath || null,
        docker_context_path: values.dockerContextPath || null,
        docker_build_stage: values.dockerBuildStage || null,
        railpack_version: values.buildType === 'RAILPACK' ? values.railpackVersion || null : service.railpack_version,
        heroku_version: values.buildType === 'HEROKU' ? values.herokuVersion || null : service.heroku_version,
        publish_directory: values.publishDirectory || null,
        is_static_spa: values.isStaticSpa,
        install_command: values.installCommand || null,
        build_command: values.buildCommand || null,
        start_command: values.startCommand || null,
        port: Number(values.port) > 0 ? Number(values.port) : service.port,
    });

    return { values, set, payload };
}

export type BuildForm = ReturnType<typeof useBuildForm>;

function TextField({
    label,
    hint,
    value,
    onChange,
    placeholder,
}: {
    label: string;
    hint?: string;
    value: string;
    onChange: (value: string) => void;
    placeholder: string;
}) {
    return (
        <SheetField label={label} hint={hint}>
            <input
                value={value}
                onChange={(e) => onChange(e.target.value)}
                placeholder={placeholder}
                className={cn(INPUT_CLS, 'font-mono')}
            />
        </SheetField>
    );
}

export function BuildFields({ form }: { form: BuildForm }) {
    const { values, set } = form;
    const { buildType } = values;
    const isDocker = buildType === 'DOCKERFILE';
    const isStatic = buildType === 'STATIC';
    const hasInstall = buildType === 'NIXPACKS';
    const hasBuild = buildType === 'NIXPACKS' || buildType === 'RAILPACK';
    const hasStart = !isStatic && buildType !== 'PAKETO';
    const hasVersion = buildType === 'RAILPACK' || buildType === 'HEROKU';
    const hasAdvanced = hasInstall || hasBuild || hasStart || hasVersion || isDocker;
    const customised = [
        hasInstall && values.installCommand,
        hasBuild && values.buildCommand,
        hasStart && values.startCommand,
        isDocker && (values.dockerBuildStage || values.dockerContextPath !== '.'),
    ].some(Boolean);
    const [advancedOpen, setAdvancedOpen] = useState(false);

    return (
        <section className="flex flex-col gap-4">
            <SheetField label="Builder">
                <SearchSelect
                    aria-label="Build type"
                    value={buildType}
                    onValueChange={(id) => set('buildType', id)}
                    options={BUILD_TYPES.map(({ id, label, icon: Icon }) => ({
                        value: id,
                        label,
                        icon: <Icon className="size-4 shrink-0" />,
                    }))}
                />
            </SheetField>
            {isDocker && (
                <TextField
                    label="Dockerfile path"
                    value={values.dockerfilePath}
                    onChange={(v) => set('dockerfilePath', v)}
                    placeholder="Dockerfile"
                />
            )}
            {isStatic && (
                <>
                    <TextField
                        label="Publish directory"
                        value={values.publishDirectory}
                        onChange={(v) => set('publishDirectory', v)}
                        placeholder="dist"
                    />
                    <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                        <Checkbox
                            checked={values.isStaticSpa}
                            onCheckedChange={(c) => set('isStaticSpa', Boolean(c))}
                        />
                        Single-page app (fallback to index.html)
                    </label>
                </>
            )}
            {!isStatic && (
                <SheetField label="Port">
                    <input
                        type="number"
                        min={1}
                        max={65535}
                        value={values.port}
                        onChange={(e) => set('port', e.target.value)}
                        placeholder="3000"
                        className={cn(INPUT_CLS, 'font-mono')}
                    />
                </SheetField>
            )}
            {buildType === 'PAKETO' && (
                <p className="text-xs text-muted-foreground">Paketo detects everything from the repository.</p>
            )}
            {hasAdvanced && (
                <div className="flex flex-col gap-4">
                    <button
                        type="button"
                        aria-expanded={advancedOpen || customised}
                        onClick={() => setAdvancedOpen((v) => !v)}
                        className="flex w-fit cursor-pointer items-center gap-1 text-xs font-semibold text-muted-foreground hover:text-foreground"
                    >
                        <ChevronRight
                            className={cn('size-3.5 transition-transform', (advancedOpen || customised) && 'rotate-90')}
                        />
                        Advanced
                    </button>
                    {(advancedOpen || customised) && (
                        <div className="flex flex-col gap-4">
                            {hasInstall && (
                                <TextField
                                    label="Install command"
                                    value={values.installCommand}
                                    onChange={(v) => set('installCommand', v)}
                                    placeholder="npm install"
                                />
                            )}
                            {hasBuild && (
                                <TextField
                                    label="Build command"
                                    value={values.buildCommand}
                                    onChange={(v) => set('buildCommand', v)}
                                    placeholder="npm run build"
                                />
                            )}
                            {hasStart && (
                                <TextField
                                    label="Start command"
                                    value={values.startCommand}
                                    onChange={(v) => set('startCommand', v)}
                                    placeholder="npm start"
                                />
                            )}
                            {isDocker && (
                                <div className="grid gap-4 sm:grid-cols-2">
                                    <TextField
                                        label="Context path"
                                        value={values.dockerContextPath}
                                        onChange={(v) => set('dockerContextPath', v)}
                                        placeholder="."
                                    />
                                    <TextField
                                        label="Target stage"
                                        value={values.dockerBuildStage}
                                        onChange={(v) => set('dockerBuildStage', v)}
                                        placeholder="production"
                                    />
                                </div>
                            )}
                            {buildType === 'RAILPACK' && (
                                <TextField
                                    label="Railpack version"
                                    value={values.railpackVersion}
                                    onChange={(v) => set('railpackVersion', v)}
                                    placeholder="0.15.4"
                                />
                            )}
                            {buildType === 'HEROKU' && (
                                <TextField
                                    label="Stack version"
                                    value={values.herokuVersion}
                                    onChange={(v) => set('herokuVersion', v)}
                                    placeholder="24"
                                />
                            )}
                        </div>
                    )}
                </div>
            )}
        </section>
    );
}
