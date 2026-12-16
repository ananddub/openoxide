import { router } from '@inertiajs/react';
import {
    BookOpen,
    ChevronLeft,
    ChevronRight,
    Check,
    Copy,
    FileText,
    Maximize2,
    Minimize2,
    Globe,
    Loader2,
    Link2,
    RefreshCw,
    Rocket,
    Search,
    SquareArrowOutUpRight,
} from 'lucide-react';
import { createPortal } from 'react-dom';
import { type FormEvent, useEffect, useMemo, useRef, useState } from 'react';
import { defaultServerId } from '../../lib/servers';
import { cn } from '../../lib/utils';
import { bundledTemplateLogo } from '../shared/ServiceIcon';
import { StepTimeline, WizardField } from '../shared/StepTimeline';
import { CARD_SURFACE, FilterMenu, SearchInput, ToolbarButton, ViewToggle, useViewMode } from '../ListKit';
import { Button } from '../ui/button';
import { INPUT_SURFACE_CLS, Input } from '../ui/input';
import { SearchSelect } from '../ui/search-select';
import { Switch } from '../ui/switch';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { YamlCodeEditor } from '../lazy';
import { ServerOptionIcon } from '../OsLogo';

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
    os_info?: string | null;
    is_local?: boolean | null;
}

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

const LINK_ICONS: Record<string, typeof Globe> = {
    docs: BookOpen,
    documentation: BookOpen,
    website: Globe,
    web: Globe,
    homepage: Globe,
};

function Tag({ children }: { children: string }) {
    return (
        <span className="rounded-md border border-border/60 bg-muted/50 px-1.5 py-0.5 font-mono text-[10px] leading-none text-muted-foreground">
            {children}
        </span>
    );
}

function LogoTile({ template, size }: { template: TemplateMeta; size: 'sm' | 'md' | 'lg' }) {
    return (
        <span
            className={cn(
                'flex shrink-0 items-center justify-center rounded-xl border border-border/70 bg-muted/40',
                size === 'sm' && 'size-10',
                size === 'md' && 'size-11',
                size === 'lg' && 'size-16 rounded-2xl',
            )}
        >
            <TemplateLogo
                template={template}
                className={cn(size === 'sm' && 'size-6', size === 'md' && 'size-7', size === 'lg' && 'size-10')}
            />
        </span>
    );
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
    const [activeTag, setActiveTag] = useState<string | null>(null);
    const [view, setView] = useViewMode('templategallerysheet', 'grid');

    const [selected, setSelected] = useState<TemplateMeta | null>(null);
    const [showDetail, setShowDetail] = useState(false);
    const fileRequest = useRef(0);
    const [activeFileTab, setActiveFileTab] = useState<'compose' | 'toml'>('compose');
    const [composeYaml, setComposeYaml] = useState<string>('');
    const [templateToml, setTemplateToml] = useState<string>('');
    const [loadingFiles, setLoadingFiles] = useState(false);

    const [filesExpanded, setFilesExpanded] = useState(false);
    const [copied, setCopied] = useState(false);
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

    const categoryOptions = useMemo(() => {
        const counts = new Map<string, number>();
        for (const t of templates) for (const tag of t.tags ?? []) counts.set(tag, (counts.get(tag) ?? 0) + 1);
        const tags = [...counts.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
        return [
            { value: '', label: 'All categories' },
            ...tags.map(([tag, count]) => ({ value: tag, label: tag, detail: String(count), inlineDetail: true })),
        ];
    }, [templates]);

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return templates.filter(
            (t) =>
                (!activeTag || t.tags?.includes(activeTag)) &&
                (!q ||
                    t.name.toLowerCase().includes(q) ||
                    t.description?.toLowerCase().includes(q) ||
                    t.tags?.some((tag) => tag.toLowerCase().includes(q))),
        );
    }, [templates, search, activeTag]);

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
        {
            id: 'template',
            label: 'Template',
            summary: [selected?.name, selected?.version].filter(Boolean).join(' · '),
        },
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

    const fileTabs = (
        <div role="tablist" aria-label="Template files" className="flex items-stretch self-stretch">
            {(
                [
                    ['compose', 'docker-compose.yml'],
                    ['toml', 'template.toml'],
                ] as const
            ).map(([id, file]) => {
                const active = activeFileTab === id;
                return (
                    <button
                        key={id}
                        type="button"
                        role="tab"
                        aria-selected={active}
                        data-active={active}
                        onClick={() => setActiveFileTab(id)}
                        className={cn(
                            'relative flex h-9 cursor-pointer items-center gap-1.5 border-r border-border/60 px-3 font-mono text-xs transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset motion-reduce:transition-none',
                            active
                                ? 'z-10 -mb-px h-[calc(2.25rem+1px)] bg-card pb-px text-foreground shadow-[inset_0_2px_0_0_var(--color-primary)]'
                                : 'text-muted-foreground hover:bg-muted/60 hover:text-foreground',
                        )}
                    >
                        <FileText className={cn('size-3.5 shrink-0', active ? 'text-primary' : 'opacity-60')} />
                        {file}
                    </button>
                );
            })}
        </div>
    );

    const fileEditor = (className: string) =>
        loadingFiles ? (
            <div className="flex items-center gap-2 p-3 text-xs text-muted-foreground">
                <Loader2 className="size-3.5 animate-spin" />
                Loading template blueprint...
            </div>
        ) : (
            <YamlCodeEditor
                key={activeFileTab}
                value={activeFileTab === 'compose' ? composeYaml : templateToml}
                onChange={activeFileTab === 'compose' ? setComposeYaml : setTemplateToml}
                language={activeFileTab === 'compose' ? 'yaml' : 'toml'}
                placeholder={
                    activeFileTab === 'compose'
                        ? '# No docker-compose.yml content'
                        : '# No template.toml (no extra variables)'
                }
                className={className}
            />
        );

    useEffect(() => {
        if (!filesExpanded) return;
        const onKey = (e: KeyboardEvent) => {
            if (e.key !== 'Escape') return;
            e.stopPropagation();
            setFilesExpanded(false);
        };
        window.addEventListener('keydown', onKey, true);
        return () => window.removeEventListener('keydown', onKey, true);
    }, [filesExpanded]);

    const copyActiveFile = async () => {
        await navigator.clipboard?.writeText(activeFileTab === 'compose' ? composeYaml : templateToml);
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1500);
    };

    const expandedFiles = (
        <div
            role="dialog"
            aria-modal="true"
            aria-label="Template files"
            className="fixed inset-2 z-[100] flex flex-col overflow-hidden rounded-xl border border-border bg-background shadow-2xl sm:inset-6"
        >
            <div className="flex items-stretch border-b border-border/60 bg-muted/40 pr-3">
                {fileTabs}
                <div className="ml-auto flex items-center gap-1 self-center">
                    <button
                        type="button"
                        onClick={copyActiveFile}
                        className="inline-flex h-6 cursor-pointer items-center gap-1 rounded px-2 text-[11px] text-muted-foreground transition-colors outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
                    >
                        {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
                        {copied ? 'Copied' : 'Copy'}
                    </button>
                    <button
                        type="button"
                        aria-label="Close (Esc)"
                        title="Close (Esc)"
                        autoFocus
                        onClick={() => setFilesExpanded(false)}
                        className="inline-flex size-6 cursor-pointer items-center justify-center rounded text-muted-foreground transition-colors outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
                    >
                        <Minimize2 className="size-3.5" />
                    </button>
                </div>
            </div>
            <div className="min-h-0 flex-1 overflow-auto">
                {fileEditor('h-full min-h-full rounded-none border-0 bg-card')}
            </div>
        </div>
    );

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
                        <div className="flex min-h-0 flex-1 flex-col gap-3">
                            <div className="flex items-center gap-2">
                                <SearchInput
                                    className="flex-1"
                                    placeholder={
                                        templates.length ? `Search ${templates.length} templates…` : 'Search templates…'
                                    }
                                    value={search}
                                    onChange={(e) => setSearch(e.target.value)}
                                />
                                {categoryOptions.length > 1 && (
                                    <FilterMenu
                                        title="Category"
                                        value={activeTag ?? ''}
                                        options={categoryOptions}
                                        onChange={(v) => setActiveTag(v || null)}
                                    />
                                )}
                                <ToolbarButton
                                    icon={RefreshCw}
                                    onClick={() => void loadCatalog(true)}
                                    disabled={loadingCatalog}
                                    title="Refresh templates"
                                    aria-label="Refresh templates"
                                    className={cn('px-2.5', loadingCatalog && '[&_svg]:animate-spin')}
                                />
                                <ViewToggle view={view} onChange={setView} />
                            </div>

                            {loadingCatalog ? (
                                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                                    {[0, 1, 2, 3, 4, 5].map((i) => (
                                        <div
                                            key={i}
                                            className="h-36 animate-pulse rounded-xl border border-border bg-card"
                                        />
                                    ))}
                                </div>
                            ) : catalogError ? (
                                <div className="flex flex-col items-center justify-center gap-3 rounded-xl border border-dashed border-border bg-card p-10 text-center">
                                    <p className="text-sm text-muted-foreground">{catalogError}</p>
                                    <Button variant="outline" size="sm" onClick={() => void loadCatalog()}>
                                        Retry
                                    </Button>
                                </div>
                            ) : filtered.length === 0 ? (
                                <div className="flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-border bg-card p-10 text-center">
                                    <Search className="size-7 text-muted-foreground/40" />
                                    <p className="text-sm text-muted-foreground">
                                        {search.trim()
                                            ? `No templates match \u201c${search.trim()}\u201d.`
                                            : 'No templates in this category.'}
                                    </p>
                                    {(search || activeTag) && (
                                        <Button
                                            variant="outline"
                                            size="sm"
                                            onClick={() => {
                                                setSearch('');
                                                setActiveTag(null);
                                            }}
                                        >
                                            Clear filters
                                        </Button>
                                    )}
                                </div>
                            ) : view === 'grid' ? (
                                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                                    {filtered.map((tpl) => (
                                        <button
                                            key={tpl.id}
                                            type="button"
                                            onClick={() => void openTemplate(tpl)}
                                            className={cn(
                                                CARD_SURFACE,
                                                'cursor-pointer gap-3 p-4 text-left outline-none',
                                            )}
                                        >
                                            <div className="flex w-full items-center gap-3">
                                                <LogoTile template={tpl} size="md" />
                                                <div className="min-w-0 flex-1">
                                                    <div className="truncate text-sm font-semibold text-foreground">
                                                        {tpl.name}
                                                    </div>
                                                    <div className="truncate font-mono text-[11px] text-muted-foreground">
                                                        {tpl.version}
                                                    </div>
                                                </div>
                                            </div>
                                            <p className="line-clamp-2 min-h-8 w-full text-xs leading-relaxed text-muted-foreground">
                                                {tpl.description}
                                            </p>
                                            {tpl.tags?.length > 0 && (
                                                <div className="mt-auto flex flex-nowrap gap-1 overflow-hidden">
                                                    {tpl.tags.slice(0, 2).map((tag) => (
                                                        <Tag key={tag}>{tag}</Tag>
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
                                            className="group flex w-full cursor-pointer items-center gap-3 px-3.5 py-2.5 text-left transition-colors duration-150 outline-none hover:bg-muted/40 focus-visible:bg-muted/40"
                                        >
                                            <LogoTile template={tpl} size="sm" />
                                            <div className="min-w-0 flex-1">
                                                <div className="flex items-baseline gap-2">
                                                    <span className="truncate text-sm font-semibold text-foreground">
                                                        {tpl.name}
                                                    </span>
                                                    <span className="shrink-0 font-mono text-[11px] text-muted-foreground">
                                                        {tpl.version}
                                                    </span>
                                                </div>
                                                <div className="truncate text-xs text-muted-foreground">
                                                    {tpl.description}
                                                </div>
                                            </div>
                                            {tpl.tags?.[0] && (
                                                <span className="hidden sm:inline-flex">
                                                    <Tag>{tpl.tags[0]}</Tag>
                                                </span>
                                            )}
                                            <ChevronRight className="size-4 shrink-0 text-muted-foreground/40 transition-transform duration-150 group-hover:translate-x-0.5 group-hover:text-muted-foreground" />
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
                                            <div className="overflow-hidden rounded-xl border border-border/70 bg-card/40">
                                                <div className="flex items-start gap-3.5 p-4">
                                                    <LogoTile template={selected} size="lg" />
                                                    <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                                                        <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                                                            <h3 className="text-[15px] leading-tight font-semibold text-foreground">
                                                                {selected.name}
                                                            </h3>
                                                            {selected.version && (
                                                                <span className="font-mono text-xs text-muted-foreground">
                                                                    {selected.version}
                                                                </span>
                                                            )}
                                                        </div>
                                                        {selected.description && (
                                                            <p className="text-[13px] leading-relaxed text-muted-foreground">
                                                                {selected.description}
                                                            </p>
                                                        )}
                                                        {selected.tags?.length > 0 && (
                                                            <div className="mt-1 flex flex-wrap gap-1">
                                                                {selected.tags.map((tag) => (
                                                                    <Tag key={tag}>{tag}</Tag>
                                                                ))}
                                                            </div>
                                                        )}
                                                    </div>
                                                </div>

                                                {links.length > 0 && (
                                                    <div className="flex flex-wrap items-center gap-x-4 gap-y-1 border-t border-border/60 px-4 py-2.5">
                                                        {links.map(([label, href]) => {
                                                            const LinkIcon = LINK_ICONS[label.toLowerCase()] ?? Link2;
                                                            return (
                                                                <a
                                                                    key={label}
                                                                    href={href}
                                                                    target="_blank"
                                                                    rel="noreferrer noopener"
                                                                    className="group inline-flex items-center gap-1.5 rounded text-xs font-medium text-muted-foreground capitalize transition-colors outline-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
                                                                >
                                                                    <LinkIcon className="size-3.5" />
                                                                    {label}
                                                                    <SquareArrowOutUpRight className="size-3 opacity-0 transition-opacity group-hover:opacity-70 group-focus-visible:opacity-70" />
                                                                </a>
                                                            );
                                                        })}
                                                    </div>
                                                )}

                                                <details className="group border-t border-border/60">
                                                    <summary className="flex cursor-pointer list-none items-center gap-2 px-4 py-2.5 text-xs font-medium text-foreground select-none hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                                                        <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open:rotate-90" />
                                                        Review files
                                                        <span className="ms-auto font-mono text-[11px] font-normal text-muted-foreground">
                                                            2 files
                                                        </span>
                                                    </summary>
                                                    <div className="border-t border-border/60">
                                                        <div className="flex items-stretch border-b border-border/60 bg-muted/40 pr-3">
                                                            {fileTabs}
                                                            <button
                                                                type="button"
                                                                aria-label="Expand"
                                                                title="Expand"
                                                                onClick={() => setFilesExpanded(true)}
                                                                className="my-auto ml-auto inline-flex size-6 cursor-pointer items-center justify-center rounded text-muted-foreground transition-colors outline-none hover:bg-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
                                                            >
                                                                <Maximize2 className="size-3.5" />
                                                            </button>
                                                        </div>
                                                        {!filesExpanded &&
                                                            fileEditor('min-h-[300px] rounded-none border-0 bg-card')}
                                                        {filesExpanded && createPortal(expandedFiles, document.body)}
                                                    </div>
                                                </details>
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
                                                    searchable
                                                    options={servers.map((s) => ({
                                                        value: String(s.id),
                                                        label: s.name,
                                                        detail: s.host,
                                                        icon: <ServerOptionIcon server={s} />,
                                                    }))}
                                                />
                                            </WizardField>
                                        )}

                                        {last && (
                                            <div className="overflow-hidden rounded-xl border border-border/70 bg-card/40">
                                                <div className="flex flex-col gap-4 p-4">
                                                    <WizardField
                                                        label="Service Name"
                                                        htmlFor="tpl-service-name"
                                                        required
                                                    >
                                                        <Input
                                                            id="tpl-service-name"
                                                            autoFocus
                                                            value={name}
                                                            onChange={(e) => setName(e.target.value)}
                                                            placeholder={selected.id}
                                                        />
                                                    </WizardField>

                                                    <WizardField label="Description" htmlFor="tpl-desc" optional>
                                                        <textarea
                                                            id="tpl-desc"
                                                            rows={3}
                                                            value={description}
                                                            onChange={(e) => setDescription(e.target.value)}
                                                            placeholder="Optional notes"
                                                            className={cn(INPUT_SURFACE_CLS, 'h-auto')}
                                                        />
                                                    </WizardField>
                                                </div>

                                                {variables.length > 0 && (
                                                    <details className="group border-t border-border/60">
                                                        <summary className="flex cursor-pointer list-none items-center gap-2 px-4 py-2.5 text-xs font-medium text-foreground select-none hover:bg-muted/30 [&::-webkit-details-marker]:hidden">
                                                            <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open:rotate-90" />
                                                            Variables
                                                            <span className="rounded-full border border-border/60 bg-muted/50 px-1.5 py-0.5 font-mono text-[10px] leading-none text-muted-foreground tabular-nums">
                                                                {variables.length}
                                                            </span>
                                                            <span className="ms-auto truncate text-[11px] font-normal text-muted-foreground">
                                                                Leave blank to keep the template's value
                                                            </span>
                                                        </summary>
                                                        <div className="flex flex-col gap-3 border-t border-border/60 bg-muted/20 p-4">
                                                            {variables.map((variable) => {
                                                                const generated = isGenerated(variable.initial);
                                                                return (
                                                                    <WizardField
                                                                        key={variable.name}
                                                                        label={variable.name}
                                                                        htmlFor={`tpl-var-${variable.name}`}
                                                                        optional
                                                                    >
                                                                        <Input
                                                                            id={`tpl-var-${variable.name}`}
                                                                            value={variableValues[variable.name] ?? ''}
                                                                            onChange={(e) =>
                                                                                setVariableValues((prev) => ({
                                                                                    ...prev,
                                                                                    [variable.name]: e.target.value,
                                                                                }))
                                                                            }
                                                                            placeholder={
                                                                                generated
                                                                                    ? 'Generated on install'
                                                                                    : variable.initial
                                                                            }
                                                                            className="bg-background font-mono text-xs"
                                                                        />
                                                                    </WizardField>
                                                                );
                                                            })}
                                                        </div>
                                                    </details>
                                                )}

                                                <div className="flex items-center justify-between gap-4 border-t border-border/60 px-4 py-3">
                                                    <div className="flex min-w-0 flex-col gap-0.5">
                                                        <span className="text-[13px] font-medium text-foreground">
                                                            Deploy after install
                                                        </span>
                                                        <span className="text-xs leading-relaxed text-muted-foreground">
                                                            Start the stack right away instead of saving it as a draft.
                                                        </span>
                                                    </div>
                                                    <Switch
                                                        aria-label="Deploy after install"
                                                        checked={deployAfter}
                                                        onCheckedChange={setDeployAfter}
                                                    />
                                                </div>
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
