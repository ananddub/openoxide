import { router } from '@inertiajs/react';
import {
    ChevronLeft,
    ExternalLink,
    LayoutGrid,
    List as ListIcon,
    Loader2,
    RefreshCw,
    Rocket,
    Search,
} from 'lucide-react';
import { type FormEvent, useEffect, useMemo, useRef, useState } from 'react';
import { defaultServerId } from '../../lib/servers';
import { cn } from '../../lib/utils';
import { bundledTemplateLogo } from '../shared/ServiceIcon';
import { StepTimeline, WizardField } from '../shared/StepTimeline';
import { Button } from '../ui/button';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { YamlCodeEditor } from '../YamlCodeEditor';
import { Disclosure } from './CreateServiceSheet';

export interface TemplateMeta {
    id: string;
    name: string;
    version: string;
    description: string;
    logo: string;
    links: Record<string, string>;
    tags: string[];
}

interface EnvironmentOption {
    id: number;
    name: string;
}

interface ServerOption {
    id: number;
    name: string;
    host: string;
    status: string;
}

const INPUT_CLS =
    'flex h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50';

// Both pages stay mounted so the gallery keeps its scroll position when coming back.
const PAGE_CLS =
    'absolute inset-0 transition-[opacity,translate,visibility] duration-200 ease-out motion-reduce:transition-none';

interface TemplateVariable {
    name: string;
    initial: string;
}

// Reads the single-line entries of [variables]; multi-line or computed ones stay with the template.
function parseTemplateVariables(toml: string): TemplateVariable[] {
    const variables: TemplateVariable[] = [];
    let inVariables = false;
    for (const line of toml.split('\n')) {
        const trimmed = line.trim();
        if (trimmed.startsWith('[')) {
            inVariables = trimmed === '[variables]';
            continue;
        }
        const match = inVariables ? /^([A-Za-z_][\w-]*)\s*=\s*"([^"]*)"\s*$/.exec(trimmed) : null;
        if (match && !match[2].startsWith('${jwt')) variables.push({ name: match[1], initial: match[2] });
    }
    return variables;
}

function isGenerated(value: string) {
    return /^\$\{[^}]*\}$/.test(value);
}

function TemplateLogo({ template, className }: { template: TemplateMeta; className?: string }) {
    const [failedSrc, setFailedSrc] = useState<string>();
    const src = `/templates/${encodeURIComponent(template.id)}/logos/${encodeURIComponent(template.logo)}`;

    const Bundled = bundledTemplateLogo(template.id);
    if (Bundled) return <Bundled className={className} />;

    if (!template.logo || failedSrc === src) {
        return (
            <div
                className={cn(
                    'flex items-center justify-center rounded-lg bg-muted font-semibold text-muted-foreground',
                    className,
                )}
            >
                {template.name.charAt(0).toUpperCase()}
            </div>
        );
    }

    return (
        <img
            src={src}
            alt={`${template.name} logo`}
            loading="lazy"
            onError={() => setFailedSrc(src)}
            className={cn('rounded-lg object-contain', className)}
        />
    );
}

export function TemplateGallerySheet({
    open,
    onClose,
    projectId,
    activeEnvId,
    environments,
    servers,
}: {
    open: boolean;
    onClose: () => void;
    projectId: number;
    activeEnvId: number | null;
    environments: EnvironmentOption[];
    servers: ServerOption[];
}) {
    const [templates, setTemplates] = useState<TemplateMeta[]>([]);
    const [loadingCatalog, setLoadingCatalog] = useState(false);
    const [catalogError, setCatalogError] = useState<string | null>(null);
    const [search, setSearch] = useState('');
    const [view, setView] = useState<'grid' | 'list'>('grid');

    const [selected, setSelected] = useState<TemplateMeta | null>(null);
    const [showDetail, setShowDetail] = useState(false);
    const fileRequest = useRef(0);
    const [activeFileTab, setActiveFileTab] = useState<'compose' | 'toml'>('compose');
    const [composeYaml, setComposeYaml] = useState<string>('');
    const [templateToml, setTemplateToml] = useState<string>('');
    const [loadingFiles, setLoadingFiles] = useState(false);

    const [stepIdx, setStepIdx] = useState(0);
    const [reached, setReached] = useState(0);
    const [environmentId, setEnvironmentId] = useState<string>(
        activeEnvId ? String(activeEnvId) : environments[0]?.id ? String(environments[0].id) : '',
    );
    const [serverId, setServerId] = useState(() => defaultServerId(servers));
    const [name, setName] = useState<string>('');
    const [description, setDescription] = useState<string>('');
    const [variableValues, setVariableValues] = useState<Record<string, string>>({});
    const [deployAfter, setDeployAfter] = useState(false);
    const [submitting, setSubmitting] = useState(false);
    const [submitError, setSubmitError] = useState<string | null>(null);

    const loadCatalog = async (refresh = false) => {
        setLoadingCatalog(true);
        setCatalogError(null);
        try {
            const res = await fetch(refresh ? '/templates?refresh=true' : '/templates', {
                headers: { Accept: 'application/json' },
            });
            if (!res.ok) {
                throw new Error(`Failed to load templates (${res.status})`);
            }
            const data = (await res.json()) as TemplateMeta[];
            setTemplates(Array.isArray(data) ? data : []);
            if (refresh) {
                // Cached files belong to the old catalog.
                setSelected(null);
            }
        } catch (err) {
            setCatalogError(err instanceof Error ? err.message : 'Template registry unreachable.');
        } finally {
            setLoadingCatalog(false);
        }
    };

    useEffect(() => {
        if (!open) return;
        setEnvironmentId(activeEnvId ? String(activeEnvId) : environments[0]?.id ? String(environments[0].id) : '');
        if (templates.length === 0 && !loadingCatalog) {
            void loadCatalog();
        }
    }, [open]);

    const openTemplate = async (template: TemplateMeta) => {
        setShowDetail(true);
        if (selected?.id === template.id && (loadingFiles || composeYaml)) return;

        const request = ++fileRequest.current;
        setSelected(template);
        setVariableValues({});
        setDeployAfter(false);
        setActiveFileTab('compose');
        setComposeYaml('');
        setTemplateToml('');
        setStepIdx(0);
        setReached(0);
        setSubmitError(null);
        setName(
            template.name
                .toLowerCase()
                .replace(/[^a-z0-9]+/g, '-')
                .replace(/^-|-$/g, '') || template.id,
        );
        setDescription(template.description || '');
        setLoadingFiles(true);

        try {
            const [composeRes, tomlRes] = await Promise.all([
                fetch(`/templates/${encodeURIComponent(template.id)}/files/docker-compose.yml`, {
                    headers: { Accept: 'application/json' },
                }),
                fetch(`/templates/${encodeURIComponent(template.id)}/files/template.toml`, {
                    headers: { Accept: 'application/json' },
                }),
            ]);
            const read = async (res: Response) =>
                res.ok ? (((await res.json()) as { content?: string }).content ?? '') : '';
            const [compose, toml] = await Promise.all([read(composeRes), read(tomlRes)]);
            if (request !== fileRequest.current) return;
            setComposeYaml(compose);
            setTemplateToml(toml);
        } finally {
            if (request === fileRequest.current) setLoadingFiles(false);
        }
    };

    // Runs after the close animation, so the page doesn't swap while the sheet slides out.
    const reset = () => {
        setShowDetail(false);
        setSelected(null);
        setSubmitError(null);
    };

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        if (!q) return templates;
        return templates.filter(
            (t) =>
                t.name.toLowerCase().includes(q) ||
                t.description?.toLowerCase().includes(q) ||
                t.tags?.some((tag) => tag.toLowerCase().includes(q)),
        );
    }, [templates, search]);

    const variables = useMemo(() => parseTemplateVariables(templateToml), [templateToml]);

    const handleInstall = () => {
        if (!selected || !name.trim()) return;
        setSubmitting(true);
        setSubmitError(null);
        router.post(
            `/projects/${projectId}/services/template`,
            {
                template_id: selected.id,
                template_logo: selected.logo || null,
                environment_id: environmentId ? Number(environmentId) : null,
                server_id: serverId ? Number(serverId) : null,
                name: name.trim(),
                description: description.trim() || null,
                compose_yaml: composeYaml || null,
                template_toml: templateToml || null,
                variables: Object.fromEntries(
                    Object.entries(variableValues).filter(
                        ([key, value]) => value.trim() && variables.some((v) => v.name === key),
                    ),
                ),
                deploy: deployAfter,
            },
            {
                preserveScroll: true,
                onSuccess: () => onClose(),
                onError: (errors) => {
                    const msg = Object.values(errors)[0];
                    setSubmitError(typeof msg === 'string' ? msg : 'Failed to install template.');
                },
                onFinish: () => setSubmitting(false),
            },
        );
    };

    const links = selected ? Object.entries(selected.links ?? {}) : [];
    const last = stepIdx === 2;
    const canContinue = stepIdx === 0 ? !loadingFiles : !last || !!name.trim();
    const server = servers.find((s) => String(s.id) === serverId);

    const steps = [
        { id: 'template', label: 'Template', summary: [selected?.name, selected?.version].filter(Boolean).join(' · ') },
        { id: 'server', label: 'Server', summary: server?.name ?? 'No server' },
        { id: 'details', label: 'Name and settings', summary: name },
    ];

    const submit = (e: FormEvent) => {
        e.preventDefault();
        if (!showDetail || !selected || !canContinue || submitting) return;
        if (last) {
            handleInstall();
            return;
        }
        setStepIdx(stepIdx + 1);
        setReached((r) => Math.max(r, stepIdx + 1));
    };

    return (
        <Sheet
            open={open}
            onOpenChange={(next) => !next && onClose()}
            onOpenChangeComplete={(next) => !next && reset()}
        >
            <SheetContent className="sm:data-[side=right]:max-w-[780px]">
                <SheetHeader>
                    <SheetTitle>{showDetail && selected ? selected.name : 'Service Templates'}</SheetTitle>
                    <SheetDescription className="truncate">
                        {showDetail
                            ? 'Review configuration and deploy as a Compose stack.'
                            : 'Pick a ready-made blueprint — it installs here as a Compose stack with its variables pre-filled.'}
                    </SheetDescription>
                </SheetHeader>

                <form onSubmit={submit} className="relative min-h-0 flex-1 overflow-hidden">
                    <div
                        inert={showDetail}
                        className={cn(
                            PAGE_CLS,
                            'overflow-y-auto px-6 py-5',
                            showDetail && 'invisible -translate-x-6 opacity-0',
                        )}
                    >
                        <div className="flex min-h-0 flex-1 flex-col gap-4">
                            <div className="flex items-center gap-2">
                                <div className="relative flex-1">
                                    <Search className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground/70" />
                                    <input
                                        placeholder="Search templates..."
                                        value={search}
                                        onChange={(e) => setSearch(e.target.value)}
                                        className="flex h-9 w-full rounded-lg border border-border bg-card pr-3 pl-9 text-sm text-foreground placeholder:text-muted-foreground/60 focus:border-foreground/30 focus:outline-none"
                                    />
                                </div>
                                <Button
                                    type="button"
                                    variant="outline"
                                    size="icon"
                                    onClick={() => void loadCatalog(true)}
                                    disabled={loadingCatalog}
                                    title="Refresh templates"
                                    aria-label="Refresh templates"
                                    className="size-9"
                                >
                                    <RefreshCw className={cn('size-3.5', loadingCatalog && 'animate-spin')} />
                                </Button>
                                <div className="flex items-center rounded-lg border border-border bg-card p-0.5">
                                    <button
                                        type="button"
                                        onClick={() => setView('grid')}
                                        aria-label="Grid view"
                                        className={cn(
                                            'rounded-md p-1.5 transition-colors',
                                            view === 'grid'
                                                ? 'bg-muted text-foreground'
                                                : 'text-muted-foreground hover:text-foreground',
                                        )}
                                    >
                                        <LayoutGrid className="size-3.5" />
                                    </button>
                                    <button
                                        type="button"
                                        onClick={() => setView('list')}
                                        aria-label="List view"
                                        className={cn(
                                            'rounded-md p-1.5 transition-colors',
                                            view === 'list'
                                                ? 'bg-muted text-foreground'
                                                : 'text-muted-foreground hover:text-foreground',
                                        )}
                                    >
                                        <ListIcon className="size-3.5" />
                                    </button>
                                </div>
                            </div>

                            {loadingCatalog ? (
                                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                                    {[0, 1, 2, 3].map((i) => (
                                        <div
                                            key={i}
                                            className="h-28 animate-pulse rounded-xl border border-border bg-card"
                                        />
                                    ))}
                                </div>
                            ) : catalogError ? (
                                <div className="flex flex-col items-center justify-center gap-3 rounded-xl border border-border bg-card p-10 text-center">
                                    <p className="text-sm text-muted-foreground">{catalogError}</p>
                                    <Button variant="outline" size="sm" onClick={() => void loadCatalog()}>
                                        Retry
                                    </Button>
                                </div>
                            ) : filtered.length === 0 ? (
                                <div className="flex flex-col items-center justify-center gap-2 rounded-xl border border-border bg-card p-10 text-center">
                                    <Search className="size-7 text-muted-foreground/40" />
                                    <p className="text-sm text-muted-foreground">
                                        No templates match &ldquo;{search}&rdquo;.
                                    </p>
                                </div>
                            ) : view === 'grid' ? (
                                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                                    {filtered.map((tpl) => (
                                        <button
                                            key={tpl.id}
                                            type="button"
                                            onClick={() => void openTemplate(tpl)}
                                            className="flex cursor-pointer flex-col items-start gap-2.5 rounded-xl border border-border bg-card p-4 text-left transition-colors duration-150 hover:border-foreground/25 hover:bg-muted/30"
                                        >
                                            <div className="flex w-full items-center gap-3">
                                                <TemplateLogo template={tpl} className="size-9 shrink-0" />
                                                <div className="min-w-0 flex-1">
                                                    <div className="truncate text-sm font-semibold text-foreground">
                                                        {tpl.name}
                                                    </div>
                                                    <div className="truncate font-mono text-[11px] text-muted-foreground/80">
                                                        {tpl.version}
                                                    </div>
                                                </div>
                                            </div>
                                            <p className="line-clamp-2 w-full text-xs leading-relaxed text-muted-foreground">
                                                {tpl.description}
                                            </p>
                                            {tpl.tags?.length > 0 && (
                                                <div className="flex flex-wrap gap-1">
                                                    {tpl.tags.slice(0, 3).map((tag) => (
                                                        <span
                                                            key={tag}
                                                            className="rounded-md bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground"
                                                        >
                                                            {tag}
                                                        </span>
                                                    ))}
                                                </div>
                                            )}
                                        </button>
                                    ))}
                                </div>
                            ) : (
                                <div className="divide-y divide-border overflow-hidden rounded-xl border border-border bg-card">
                                    {filtered.map((tpl) => (
                                        <button
                                            key={tpl.id}
                                            type="button"
                                            onClick={() => void openTemplate(tpl)}
                                            className="flex w-full cursor-pointer items-center gap-3 px-4 py-3 text-left transition-colors duration-150 hover:bg-muted/30"
                                        >
                                            <TemplateLogo template={tpl} className="size-8 shrink-0" />
                                            <div className="w-36 shrink-0 truncate text-sm font-semibold text-foreground">
                                                {tpl.name}
                                            </div>
                                            <div className="min-w-0 flex-1 truncate text-xs text-muted-foreground">
                                                {tpl.description}
                                            </div>
                                            {tpl.tags?.[0] && (
                                                <span className="hidden rounded-md bg-muted px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground sm:inline-flex">
                                                    {tpl.tags[0]}
                                                </span>
                                            )}
                                            <span className="hidden rounded-md border border-border px-1.5 py-0.5 font-mono text-[10px] text-muted-foreground md:inline-flex">
                                                {tpl.version}
                                            </span>
                                        </button>
                                    ))}
                                </div>
                            )}
                        </div>
                    </div>

                    <div
                        inert={!showDetail}
                        className={cn(PAGE_CLS, 'flex flex-col', !showDetail && 'invisible translate-x-6 opacity-0')}
                    >
                        {selected && (
                            <>
                                <div key={selected.id} className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
                                    <StepTimeline steps={steps} idx={stepIdx} reached={reached} onJump={setStepIdx}>
                                        {stepIdx === 0 && (
                                            <div className="flex flex-col gap-4">
                                                {selected.description && (
                                                    <p className="text-[13px] leading-relaxed text-muted-foreground">
                                                        {selected.description}
                                                    </p>
                                                )}

                                                <div className="flex flex-wrap items-center gap-3">
                                                    <TemplateLogo template={selected} className="size-11 shrink-0" />
                                                    {selected.version && (
                                                        <span className="rounded-md border border-border bg-card px-2 py-0.5 font-mono text-[11px] text-muted-foreground">
                                                            {selected.version}
                                                        </span>
                                                    )}
                                                    {selected.tags?.length > 0 && (
                                                        <div className="flex flex-wrap gap-1.5">
                                                            {selected.tags.map((tag) => (
                                                                <span
                                                                    key={tag}
                                                                    className="rounded-md bg-muted px-2 py-0.5 font-mono text-[10px] text-muted-foreground"
                                                                >
                                                                    {tag}
                                                                </span>
                                                            ))}
                                                        </div>
                                                    )}
                                                </div>

                                                {links.length > 0 && (
                                                    <div className="flex flex-wrap gap-4">
                                                        {links.map(([label, href]) => (
                                                            <a
                                                                key={label}
                                                                href={href}
                                                                target="_blank"
                                                                rel="noreferrer noopener"
                                                                className="inline-flex items-center gap-1 text-xs font-medium text-primary hover:underline"
                                                            >
                                                                <ExternalLink className="size-3" />
                                                                {label}
                                                            </a>
                                                        ))}
                                                    </div>
                                                )}

                                                <Disclosure
                                                    title="Review files"
                                                    hint="docker-compose.yml · template.toml"
                                                >
                                                    <div className="flex items-center gap-1 border-b border-border">
                                                        <button
                                                            type="button"
                                                            onClick={() => setActiveFileTab('compose')}
                                                            className={cn(
                                                                'border-b-2 px-3 py-1.5 text-xs font-medium transition-colors',
                                                                activeFileTab === 'compose'
                                                                    ? 'border-foreground text-foreground'
                                                                    : 'border-transparent text-muted-foreground hover:text-foreground',
                                                            )}
                                                        >
                                                            docker-compose.yml
                                                        </button>
                                                        <button
                                                            type="button"
                                                            onClick={() => setActiveFileTab('toml')}
                                                            className={cn(
                                                                'border-b-2 px-3 py-1.5 text-xs font-medium transition-colors',
                                                                activeFileTab === 'toml'
                                                                    ? 'border-foreground text-foreground'
                                                                    : 'border-transparent text-muted-foreground hover:text-foreground',
                                                            )}
                                                        >
                                                            template.toml
                                                        </button>
                                                    </div>

                                                    <div className="overflow-hidden rounded-xl border border-border bg-card">
                                                        {loadingFiles ? (
                                                            <div className="flex items-center gap-2 p-4 text-xs text-muted-foreground">
                                                                <Loader2 className="size-3.5 animate-spin" />
                                                                Loading template blueprint...
                                                            </div>
                                                        ) : (
                                                            <YamlCodeEditor
                                                                key={activeFileTab}
                                                                value={
                                                                    activeFileTab === 'compose'
                                                                        ? composeYaml
                                                                        : templateToml
                                                                }
                                                                onChange={
                                                                    activeFileTab === 'compose'
                                                                        ? setComposeYaml
                                                                        : setTemplateToml
                                                                }
                                                                language={activeFileTab === 'compose' ? 'yaml' : 'toml'}
                                                                placeholder={
                                                                    activeFileTab === 'compose'
                                                                        ? '# No docker-compose.yml content'
                                                                        : '# No template.toml (no extra variables)'
                                                                }
                                                                className="min-h-[360px] bg-card"
                                                            />
                                                        )}
                                                    </div>
                                                </Disclosure>
                                            </div>
                                        )}

                                        {stepIdx === 1 && (
                                            <WizardField label="Target Server" htmlFor="tpl-server">
                                                <SearchSelect
                                                    id="tpl-server"
                                                    className="text-sm"
                                                    searchPlaceholder="Search by name or host…"
                                                    value={serverId}
                                                    onValueChange={setServerId}
                                                    placeholder="No servers yet. Add one before deploying."
                                                    options={servers.map((s) => ({
                                                        value: String(s.id),
                                                        label: s.name,
                                                        detail: s.host,
                                                    }))}
                                                />
                                            </WizardField>
                                        )}

                                        {last && (
                                            <div className="flex flex-col gap-4">
                                                <WizardField label="Service Name" htmlFor="tpl-service-name" required>
                                                    <input
                                                        id="tpl-service-name"
                                                        autoFocus
                                                        value={name}
                                                        onChange={(e) => setName(e.target.value)}
                                                        placeholder={selected.id}
                                                        className={INPUT_CLS}
                                                    />
                                                </WizardField>

                                                <WizardField label="Description" htmlFor="tpl-desc" optional>
                                                    <input
                                                        id="tpl-desc"
                                                        value={description}
                                                        onChange={(e) => setDescription(e.target.value)}
                                                        placeholder="Optional notes"
                                                        className={INPUT_CLS}
                                                    />
                                                </WizardField>

                                                {variables.length > 0 && (
                                                    <Disclosure
                                                        title="Variables"
                                                        hint="Leave blank to keep the template's value"
                                                    >
                                                        <div className="flex flex-col gap-3">
                                                            {variables.map((variable) => (
                                                                <WizardField
                                                                    key={variable.name}
                                                                    label={variable.name}
                                                                    htmlFor={`tpl-var-${variable.name}`}
                                                                    optional
                                                                >
                                                                    <input
                                                                        id={`tpl-var-${variable.name}`}
                                                                        value={variableValues[variable.name] ?? ''}
                                                                        onChange={(e) =>
                                                                            setVariableValues((prev) => ({
                                                                                ...prev,
                                                                                [variable.name]: e.target.value,
                                                                            }))
                                                                        }
                                                                        placeholder={
                                                                            isGenerated(variable.initial)
                                                                                ? 'Generated on install'
                                                                                : variable.initial
                                                                        }
                                                                        className={cn(INPUT_CLS, 'font-mono text-xs')}
                                                                    />
                                                                </WizardField>
                                                            ))}
                                                        </div>
                                                    </Disclosure>
                                                )}

                                                <label className="flex cursor-pointer items-center gap-2.5 text-[13px] text-foreground">
                                                    <input
                                                        type="checkbox"
                                                        checked={deployAfter}
                                                        onChange={(e) => setDeployAfter(e.target.checked)}
                                                        className="size-4 accent-primary"
                                                    />
                                                    Deploy after install
                                                </label>
                                            </div>
                                        )}
                                    </StepTimeline>
                                </div>

                                {submitError && (
                                    <p
                                        role="alert"
                                        className="border-t bg-destructive/10 px-6 py-2.5 text-xs text-destructive"
                                    >
                                        {submitError}
                                    </p>
                                )}

                                <SheetFooter className="justify-between">
                                    <Button
                                        type="button"
                                        variant="outline"
                                        onClick={() => (stepIdx > 0 ? setStepIdx(stepIdx - 1) : setShowDetail(false))}
                                        disabled={submitting}
                                        className="gap-1.5"
                                    >
                                        <ChevronLeft className="size-4" />
                                        Back
                                    </Button>
                                    <div className="flex items-center gap-2">
                                        {environments.length > 0 && (
                                            <SearchSelect
                                                aria-label="Environment"
                                                className="w-44"
                                                searchPlaceholder="Search environments…"
                                                value={environmentId}
                                                onValueChange={setEnvironmentId}
                                                options={environments.map((env) => ({
                                                    value: String(env.id),
                                                    label: env.name,
                                                }))}
                                            />
                                        )}
                                        <Button
                                            type="submit"
                                            disabled={!canContinue || submitting}
                                            className="min-w-32 gap-1.5"
                                        >
                                            {last && <Rocket className="size-3.5" />}
                                            {!last ? 'Continue' : submitting ? 'Installing...' : 'Create Service'}
                                        </Button>
                                    </div>
                                </SheetFooter>
                            </>
                        )}
                    </div>
                </form>
            </SheetContent>
        </Sheet>
    );
}
