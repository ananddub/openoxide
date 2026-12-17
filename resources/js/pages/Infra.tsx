import { MergeView } from '@codemirror/merge';
import { EditorState } from '@codemirror/state';
import { EditorView, lineNumbers } from '@codemirror/view';
import { Dialog as DialogPrimitive } from '@base-ui/react/dialog';
import { Head, Link, router, useHttp } from '@inertiajs/react';
import {
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Check,
    Copy,
    FileCode,
    FilePlus,
    Folder,
    FolderOpen,
    FolderPlus,
    GitCompare,
    Lock,
    LockOpen,
    MoreVertical,
    Maximize2,
    Minimize2,
    RefreshCw,
    RotateCw,
    Rocket,
    ScrollText,
    Server as ServerIcon,
    Trash2,
    TriangleAlert,
    X,
} from 'lucide-react';
import { type ReactNode, type WheelEvent, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { toast } from '../lib/toast';
import { copyText } from '../lib/clipboard';
import { SectionHeader } from '../components/ListKit';
import { YamlCodeEditor } from '../components/lazy';
import { LogViewer } from '../components/services/LogViewer';
import { Button } from '../components/ui/button';
import { Checkbox } from '../components/ui/checkbox';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../components/ui/dropdown';
import { SearchSelect } from '../components/ui/search-select';
import { codeExtensions } from '../lib/codemirror';
import { ServerOptionIcon } from '../components/OsLogo';

type ProxyStatus = 'not_installed' | 'running' | 'stopped' | 'error';
type ProxyMode = 'container' | 'swarm_service';

interface ServerItem {
    id: number;
    name: string;
    host: string;
    port: number;
    os_info?: string | null;
    is_local?: boolean | null;
    status: 'pending' | 'online' | 'offline';
    proxy_status: ProxyStatus;
    proxy_mode?: ProxyMode | null;
    swarm_role?: 'manager' | 'worker' | null;
    proxy_acme_email: string | null;
    proxy_https_enabled: boolean;
    proxy_http_redirect: boolean;
}

interface TraefikFileTreeNode {
    name: string;
    display_name?: string;
    relative_path: string;
    node_type: 'file' | 'directory';
    size: number;
    is_readonly: boolean;
    modified_at: number;
    children: TraefikFileTreeNode[];
}

interface TraefikFileContent {
    path: string;
    content: string;
    is_readonly: boolean;
}

interface ProxyStatusReport {
    status: ProxyStatus;
}

interface OpenFile {
    id: number;
    path: string;
    state: 'loading' | 'error' | 'ready';
    error?: string;
    original: string;
    content: string;
    readOnly: boolean;
    locked: boolean;
    skipValidation: boolean;
}

const STATIC_CONFIG = 'traefik.yml';
const NEW_FILE_TEMPLATE = `# Dynamic configuration. Traefik reloads it as soon as it is saved.
# http:
#   routers:
#     my-app:
#       rule: Host(\`app.example.com\`)
#       service: my-app
#   services:
#     my-app:
#       loadBalancer:
#         servers:
#           - url: http://my-app:3000
`;

function isModified(file: OpenFile): boolean {
    return file.state === 'ready' && file.original !== file.content;
}

function fileName(path: string): string {
    return path.slice(path.lastIndexOf('/') + 1);
}

function firstError(errors: Record<string, string>, fallback: string): string {
    return Object.values(errors)[0] ?? fallback;
}

function flattenFiles(nodes: TraefikFileTreeNode[]): TraefikFileTreeNode[] {
    const out: TraefikFileTreeNode[] = [];
    for (const node of nodes) {
        if (node.node_type === 'file') {
            out.push(node);
        } else {
            out.push(...flattenFiles(node.children));
        }
    }
    return out;
}

function filterTreeNodes(nodes: TraefikFileTreeNode[], query: string): TraefikFileTreeNode[] {
    const q = query.trim().toLowerCase();
    if (!q) return nodes;

    const result: TraefikFileTreeNode[] = [];
    for (const node of nodes) {
        if (node.node_type === 'file') {
            if (
                node.name.toLowerCase().includes(q) ||
                node.display_name?.toLowerCase().includes(q) ||
                node.relative_path.toLowerCase().includes(q)
            ) {
                result.push(node);
            }
        } else {
            const matchingChildren = filterTreeNodes(node.children, q);
            if (matchingChildren.length > 0 || node.name.toLowerCase().includes(q)) {
                result.push({ ...node, children: matchingChildren });
            }
        }
    }
    return result;
}

type EntryKind = TraefikFileTreeNode['node_type'];

interface Draft {
    parent: string;
    kind: EntryKind;
}

function parentOf(path: string): string {
    return path.slice(0, Math.max(path.lastIndexOf('/'), 0));
}

function joinPath(parent: string, name: string): string {
    return parent ? `${parent}/${name}` : name;
}

function ancestorsOf(path: string): string[] {
    const parts = path.split('/').filter(Boolean);
    return parts.map((_, index) => parts.slice(0, index + 1).join('/'));
}

function findNode(nodes: TraefikFileTreeNode[], path: string): TraefikFileTreeNode | undefined {
    for (const node of nodes) {
        if (node.relative_path === path) return node;
        const child = findNode(node.children, path);
        if (child) return child;
    }
}

function insertNode(nodes: TraefikFileTreeNode[], path: string, kind: EntryKind, prefix = ''): TraefikFileTreeNode[] {
    const [name, ...rest] = path.split('/');
    const relative_path = joinPath(prefix, name);
    const existing = nodes.find((node) => node.name === name);
    const node: TraefikFileTreeNode = existing ?? {
        name,
        relative_path,
        node_type: rest.length > 0 ? 'directory' : kind,
        size: 0,
        is_readonly: false,
        modified_at: 0,
        children: [],
    };
    const next =
        rest.length > 0
            ? {
                  ...node,
                  children: insertNode(node.children, rest.join('/'), kind, relative_path),
              }
            : node;

    return [...nodes.filter((other) => other !== existing), next].sort(
        (a, b) =>
            Number(b.node_type === 'directory') - Number(a.node_type === 'directory') || a.name.localeCompare(b.name),
    );
}

/** Turns what was typed into a path under the Traefik directory, or says why it cannot be created. */
function resolveEntry(
    tree: TraefikFileTreeNode[],
    { parent, kind }: Draft,
    typed: string,
): { path: string; error?: undefined } | { error: string } {
    let name = typed.trim();
    const segments = name.split('/');
    if (segments.some((segment) => !/^[\w-][\w.-]*$/.test(segment))) {
        return {
            error: 'Use letters, numbers, dot, dash or underscore. Names cannot start with a dot.',
        };
    }
    if (kind === 'file' && !/\.ya?ml$/.test(name)) {
        if (segments[segments.length - 1].includes('.')) return { error: 'Only .yml and .yaml files can be created.' };
        name += '.yml';
    }
    const path = joinPath(parent, name);
    if (findNode(tree, path)) return { error: `${path} already exists.` };
    const blocker = ancestorsOf(parentOf(path)).find((dir) => findNode(tree, dir)?.node_type === 'file');
    if (blocker) return { error: `${blocker} is a file, not a folder.` };
    if (path.split('/').length > (kind === 'file' ? 3 : 2)) {
        return { error: 'Too deep: folders can be at most two levels.' };
    }
    return { path };
}

const TREE_ROW =
    'flex h-7 w-full shrink-0 cursor-pointer items-center gap-1.5 pr-2 text-left text-[13px] outline-none focus-visible:ring-1 focus-visible:ring-ring focus-visible:ring-inset';
const TREE_HOVER = 'text-muted-foreground hover:bg-muted hover:text-foreground';
const TREE_SELECTED = 'bg-muted font-medium text-foreground';

function treeIndent(level: number) {
    return { paddingLeft: `${level * 10 + 10}px` };
}

function NewEntryInput({
    draft,
    tree,
    level,
    onCreate,
    onCancel,
}: {
    draft: Draft;
    tree: TraefikFileTreeNode[];
    level: number;
    onCreate: (path: string, kind: EntryKind) => Promise<string | null>;
    onCancel: () => void;
}) {
    const [name, setName] = useState('');
    const [failure, setFailure] = useState<string | null>(null);
    const [isCreating, setIsCreating] = useState(false);
    const entry = name.trim() ? resolveEntry(tree, draft, name) : null;
    const error = isCreating ? null : (entry?.error ?? failure);
    const Icon = isCreating ? RefreshCw : draft.kind === 'file' ? FileCode : Folder;

    const submit = async () => {
        if (isCreating || entry === null || entry.error !== undefined) return;
        setIsCreating(true);
        const message = await onCreate(entry.path, draft.kind);
        if (message === null) return;
        setFailure(message);
        setIsCreating(false);
    };

    return (
        <div className="w-full shrink-0">
            <div style={treeIndent(level)} className="flex h-7 items-center gap-1.5 pr-2">
                <span className="w-3.5 shrink-0" />
                <Icon className={`size-3.5 shrink-0 opacity-70 ${isCreating ? 'animate-spin' : ''}`} />
                <input
                    autoFocus
                    aria-label={draft.kind === 'file' ? 'New file name' : 'New folder name'}
                    aria-invalid={error !== null}
                    value={name}
                    readOnly={isCreating}
                    spellCheck={false}
                    placeholder={draft.kind === 'file' ? 'name.yml' : 'folder name'}
                    onChange={(event) => {
                        setName(event.target.value);
                        setFailure(null);
                    }}
                    onKeyDown={(event) => {
                        if (event.key === 'Enter') void submit();
                        if (event.key === 'Escape') {
                            // Keeps the same keypress from also leaving fullscreen.
                            event.preventDefault();
                            onCancel();
                        }
                    }}
                    onBlur={() => !isCreating && onCancel()}
                    className={`h-6 min-w-0 flex-1 rounded-md border bg-background px-1.5 text-[13px] outline-none placeholder:text-muted-foreground ${
                        error ? 'border-rose-500' : 'border-ring'
                    }`}
                />
            </div>
            {error && (
                <p
                    role="alert"
                    className="mr-2 ml-8 rounded-md border border-rose-500/40 bg-rose-500/10 px-1.5 py-1 text-[11px] leading-4 break-words text-rose-700 dark:text-rose-300"
                >
                    {error}
                </p>
            )}
        </div>
    );
}

function NewEntryButtons({ folder, onNew }: { folder: string; onNew: (parent: string, kind: EntryKind) => void }) {
    const where = folder || 'traefik';
    const button =
        'flex size-5 cursor-pointer items-center justify-center rounded hover:bg-black/10 dark:hover:bg-white/10';
    // A folder two levels down can hold files but no more folders.
    const allowFolder = folder.split('/').filter(Boolean).length < 2;

    return (
        <div className="flex shrink-0 items-center gap-0.5 pr-1.5">
            <button
                type="button"
                title={`New file in ${where}`}
                aria-label={`New file in ${where}`}
                onClick={() => onNew(folder, 'file')}
                className={button}
            >
                <FilePlus className="size-3.5" />
            </button>
            {allowFolder && (
                <button
                    type="button"
                    title={`New folder in ${where}`}
                    aria-label={`New folder in ${where}`}
                    onClick={() => onNew(folder, 'directory')}
                    className={button}
                >
                    <FolderPlus className="size-3.5" />
                </button>
            )}
        </div>
    );
}

interface TreeControls {
    selected: string | null;
    collapsed: ReadonlySet<string>;
    draft: Draft | null;
    draftInput: (level: number) => ReactNode;
    onSelectFile: (path: string) => void;
    onToggleFolder: (path: string) => void;
    onNew: (parent: string, kind: EntryKind) => void;
}

function TreeNode({
    item,
    controls,
    level = 0,
}: {
    item: TraefikFileTreeNode;
    controls: TreeControls;
    level?: number;
}) {
    const isSelected = controls.selected === item.relative_path;

    if (item.node_type === 'file') {
        return (
            <button
                type="button"
                onClick={() => controls.onSelectFile(item.relative_path)}
                style={treeIndent(level)}
                aria-current={isSelected}
                className={`${TREE_ROW} ${isSelected ? TREE_SELECTED : TREE_HOVER}`}
            >
                <span className="w-3.5 shrink-0" />
                <FileCode className={`size-3.5 shrink-0 text-muted-foreground`} />
                <span className="truncate" title={item.relative_path}>
                    {item.display_name ?? item.name}
                </span>
                {item.is_readonly && <Lock aria-label="Read-only" className="ml-auto size-3 shrink-0 opacity-60" />}
            </button>
        );
    }

    const isOpen = !controls.collapsed.has(item.relative_path);
    const Chevron = isOpen ? ChevronDown : ChevronRight;
    const FolderIcon = isOpen ? FolderOpen : Folder;

    return (
        <div className="w-full">
            <div className={`group flex items-center ${isSelected ? TREE_SELECTED : TREE_HOVER}`}>
                <button
                    type="button"
                    onClick={() => controls.onToggleFolder(item.relative_path)}
                    style={treeIndent(level)}
                    aria-expanded={isOpen}
                    className={`${TREE_ROW} min-w-0 flex-1`}
                >
                    <Chevron className="size-3.5 shrink-0" />
                    <FolderIcon className="size-3.5 shrink-0 text-muted-foreground" />
                    <span className="truncate">{item.name}</span>
                </button>
                <div className="hidden group-focus-within:block group-hover:block pointer-coarse:block">
                    <NewEntryButtons folder={item.relative_path} onNew={controls.onNew} />
                </div>
            </div>
            {isOpen && (
                <>
                    {controls.draft?.parent === item.relative_path && controls.draftInput(level + 1)}
                    {item.children.map((child) => (
                        <TreeNode key={child.relative_path} item={child} controls={controls} level={level + 1} />
                    ))}
                </>
            )}
        </div>
    );
}

interface ConfirmRequest {
    title: string;
    message: string;
    confirmLabel: string;
    destructive?: boolean;
    onConfirm: () => void;
}

function ConfirmDialog({ request, onClose }: { request: ConfirmRequest | null; onClose: () => void }) {
    const [shown, setShown] = useState(request);
    useEffect(() => {
        if (request) setShown(request);
    }, [request]);

    return (
        <DialogPrimitive.Root open={request !== null} onOpenChange={(open) => !open && onClose()}>
            <DialogPrimitive.Portal>
                <DialogPrimitive.Backdrop className="fixed inset-0 z-50 bg-black/50 backdrop-blur-[2px]" />
                <DialogPrimitive.Popup className="fixed top-1/2 left-1/2 z-50 w-[calc(100%-2rem)] max-w-md -translate-x-1/2 -translate-y-1/2 overflow-hidden rounded-xl border border-border bg-card text-foreground shadow-2xl">
                    <div className="px-6 py-5">
                        <DialogPrimitive.Title className="text-base font-bold tracking-tight">
                            {shown?.title}
                        </DialogPrimitive.Title>
                        <DialogPrimitive.Description className="mt-2 text-[13px] leading-relaxed text-muted-foreground">
                            {shown?.message}
                        </DialogPrimitive.Description>
                    </div>
                    <div className="flex justify-end gap-2 border-t border-border bg-muted/20 px-6 py-3">
                        <Button
                            variant="outline"
                            size="sm"
                            onClick={onClose}
                            className="h-8 rounded-lg text-[13px] font-medium"
                        >
                            Cancel
                        </Button>
                        <Button
                            variant={shown?.destructive ? 'destructive' : 'default'}
                            size="sm"
                            autoFocus
                            onClick={() => {
                                shown?.onConfirm();
                                onClose();
                            }}
                            className="h-8 rounded-lg text-[13px] font-medium"
                        >
                            {shown?.confirmLabel}
                        </Button>
                    </div>
                </DialogPrimitive.Popup>
            </DialogPrimitive.Portal>
        </DialogPrimitive.Root>
    );
}

function Modal({
    title,
    subtitle,
    onClose,
    children,
}: {
    title: string;
    subtitle: string;
    onClose: () => void;
    children: ReactNode;
}) {
    return (
        <DialogPrimitive.Root open onOpenChange={(open) => !open && onClose()}>
            <DialogPrimitive.Portal>
                <DialogPrimitive.Backdrop className="fixed inset-0 z-50 bg-black/50 backdrop-blur-[2px]" />
                <DialogPrimitive.Popup className="fixed top-1/2 left-1/2 z-50 grid max-h-[85vh] w-[calc(100%-2rem)] max-w-5xl -translate-x-1/2 -translate-y-1/2 grid-cols-1 grid-rows-[auto_minmax(0,1fr)_auto] overflow-hidden rounded-xl border border-border bg-card text-foreground shadow-2xl">
                    <div className="border-b border-border px-6 py-4">
                        <DialogPrimitive.Title className="text-base font-bold tracking-tight">
                            {title}
                        </DialogPrimitive.Title>
                        <p className="mt-0.5 font-mono text-xs break-all text-muted-foreground">{subtitle}</p>
                    </div>
                    {children}
                    <div className="flex justify-end border-t border-border bg-muted/20 px-6 py-3">
                        <Button
                            variant="outline"
                            size="sm"
                            onClick={onClose}
                            className="h-8 rounded-lg text-[13px] font-medium"
                        >
                            Close
                        </Button>
                    </div>
                </DialogPrimitive.Popup>
            </DialogPrimitive.Portal>
        </DialogPrimitive.Root>
    );
}

function TraefikDiffModal({
    onClose,
    path,
    original,
    modified,
}: {
    onClose: () => void;
    path: string;
    original: string;
    modified: string;
}) {
    const mount = useCallback(
        (parent: HTMLDivElement) => {
            const side = (doc: string) => ({
                doc,
                extensions: [
                    lineNumbers(),
                    ...codeExtensions('yaml'),
                    EditorState.readOnly.of(true),
                    EditorView.editable.of(false),
                    EditorView.lineWrapping,
                ],
            });
            const view = new MergeView({
                a: side(original),
                b: side(modified),
                parent,
                collapseUnchanged: { margin: 3, minSize: 6 },
                gutter: true,
            });
            return () => view.destroy();
        },
        [original, modified],
    );

    return (
        <Modal title="Unsaved changes" subtitle={path} onClose={onClose}>
            <div className="min-h-0 overflow-auto">
                <div className="grid grid-cols-2 border-b border-border text-[10px] font-bold tracking-wider uppercase">
                    <span className="px-4 py-2 text-rose-700 dark:text-rose-400">Saved</span>
                    <span className="px-4 py-2 text-emerald-700 dark:text-emerald-400">Editor</span>
                </div>
                {original === modified && (
                    <p className="px-4 py-3 text-xs text-muted-foreground">No changes to compare.</p>
                )}
                <div ref={mount} />
            </div>
        </Modal>
    );
}

function TraefikLogsModal({
    serverId,
    serverName,
    onClose,
}: {
    serverId: number;
    serverName: string;
    onClose: () => void;
}) {
    const [output, setOutput] = useState('');
    const [isStreaming, setIsStreaming] = useState(true);
    const [attempt, setAttempt] = useState(0);

    useEffect(() => {
        setOutput('');
        setIsStreaming(true);
        const stream = new EventSource(`/infra/servers/${serverId}/logs`);
        const finish = () => {
            stream.close();
            setIsStreaming(false);
        };
        stream.addEventListener('output', (event) => {
            const { text } = JSON.parse((event as MessageEvent<string>).data) as {
                text: string;
            };
            setOutput((previous) => previous + text);
        });
        stream.addEventListener('done', finish);
        stream.onerror = () => {
            setOutput((previous) => previous || 'Could not read the Traefik logs.');
            finish();
        };
        return () => stream.close();
    }, [serverId, attempt]);

    return (
        <Modal title="Traefik logs" subtitle={`${serverName} · last 200 lines`} onClose={onClose}>
            <LogViewer
                logs={output}
                live={isStreaming}
                emptyText={isStreaming ? 'Loading logs...' : 'No log output.'}
                bodyClassName="h-[55vh] flex-initial"
                actions={
                    <Button
                        variant="outline"
                        size="sm"
                        disabled={isStreaming}
                        onClick={() => setAttempt((n) => n + 1)}
                        className="h-7 gap-1.5 text-xs"
                    >
                        <RefreshCw className={`size-3 ${isStreaming ? 'animate-spin' : ''}`} /> Reload
                    </Button>
                }
            />
        </Modal>
    );
}

function copyPath(label: string, path: string) {
    void copyText(path).then((ok) => {
        if (ok) toast.success(`${label} path copied`);
    });
}

function EditorTabs({
    tabs,
    activePath,
    onSelect,
    onClose,
    trailing,
    labels,
}: {
    labels: Map<string, string>;
    tabs: OpenFile[];
    activePath: string | null;
    onSelect: (path: string) => void;
    onClose: (tab: OpenFile) => void;
    trailing?: ReactNode;
}) {
    const stripRef = useRef<HTMLDivElement>(null);
    const [canScrollLeft, setCanScrollLeft] = useState(false);
    const [canScrollRight, setCanScrollRight] = useState(false);

    const updateScroll = useCallback(() => {
        const el = stripRef.current;
        if (!el) return;
        setCanScrollLeft(el.scrollLeft > 0);
        setCanScrollRight(el.scrollLeft + el.clientWidth < el.scrollWidth - 1);
    }, []);

    useEffect(() => {
        const el = stripRef.current;
        if (!el) return;
        updateScroll();
        const observer = new ResizeObserver(updateScroll);
        observer.observe(el);
        return () => observer.disconnect();
    }, [updateScroll, tabs]);

    useEffect(() => {
        if (!activePath) return;
        const active = Array.from(stripRef.current?.querySelectorAll<HTMLElement>('[role="tab"]') ?? []).find(
            (node) => node.title === activePath,
        );
        active?.scrollIntoView({
            behavior: 'smooth',
            block: 'nearest',
            inline: 'nearest',
        });
    }, [activePath, tabs.length]);

    const scrollByPage = (direction: -1 | 1) => {
        const el = stripRef.current;
        el?.scrollBy({
            left: direction * Math.max(el.clientWidth * 0.6, 120),
            behavior: 'smooth',
        });
    };

    const onWheel = (event: WheelEvent<HTMLDivElement>) => {
        const el = event.currentTarget;
        if (el.scrollWidth <= el.clientWidth || Math.abs(event.deltaY) <= Math.abs(event.deltaX)) return;
        el.scrollLeft += event.deltaY;
    };

    const arrowClass =
        'flex w-7 shrink-0 cursor-pointer items-center justify-center text-muted-foreground hover:bg-muted hover:text-foreground';

    return (
        <div className="relative flex h-9 shrink-0 items-stretch bg-muted/30">
            <div className="pointer-events-none absolute inset-x-0 bottom-0 h-px bg-border/60" />
            {canScrollLeft && (
                <button
                    type="button"
                    aria-label="Scroll tabs left"
                    onClick={() => scrollByPage(-1)}
                    className={`${arrowClass} border-r border-border/60`}
                >
                    <ChevronLeft className="size-4" />
                </button>
            )}
            <div
                ref={stripRef}
                role="tablist"
                onScroll={updateScroll}
                onWheel={onWheel}
                className="no-scrollbar flex min-w-0 flex-1 overflow-x-auto overflow-y-hidden"
            >
                {tabs.map((tab) => {
                    const active = tab.path === activePath;
                    const modified = isModified(tab);
                    return (
                        <div
                            key={tab.path}
                            onAuxClick={(event) => event.button === 1 && onClose(tab)}
                            className={`group flex h-full shrink-0 items-center border-r border-r-border/60 pr-1.5 text-[13px] ${
                                active
                                    ? 'relative z-10 bg-card font-medium text-foreground'
                                    : 'text-muted-foreground hover:text-foreground'
                            }`}
                        >
                            <button
                                type="button"
                                role="tab"
                                aria-selected={active}
                                title={tab.path}
                                onClick={() => onSelect(tab.path)}
                                className="flex h-full cursor-pointer items-center gap-1.5 pr-1.5 pl-3"
                            >
                                <FileCode className="size-3.5 text-muted-foreground" />
                                {labels.get(tab.path) ?? fileName(tab.path)}
                                {tab.state === 'ready' && (tab.readOnly || tab.locked) && (
                                    <Lock aria-label="Locked" className="size-3 opacity-60" />
                                )}
                            </button>
                            <button
                                type="button"
                                aria-label={`Close ${tab.path}${modified ? ' (unsaved)' : ''}`}
                                onClick={() => onClose(tab)}
                                className="flex size-5 cursor-pointer items-center justify-center rounded hover:bg-muted"
                            >
                                {modified && <span className="size-2 rounded-full bg-current group-hover:hidden" />}
                                <X
                                    className={`size-3.5 ${
                                        modified
                                            ? 'hidden group-hover:block'
                                            : active
                                              ? ''
                                              : 'opacity-0 group-focus-within:opacity-100 group-hover:opacity-100'
                                    }`}
                                />
                            </button>
                        </div>
                    );
                })}
            </div>
            {canScrollRight && (
                <button
                    type="button"
                    aria-label="Scroll tabs right"
                    onClick={() => scrollByPage(1)}
                    className={`${arrowClass} border-l border-border/60`}
                >
                    <ChevronRight className="size-4" />
                </button>
            )}
            {trailing && <div className="flex shrink-0 items-center gap-1.5 px-2">{trailing}</div>}
        </div>
    );
}

function configHint(path: string): string {
    if (path === STATIC_CONFIG) {
        return 'Static config: changes take effect only after Traefik is restarted.';
    }
    if (path.startsWith('dynamic/')) {
        return 'Dynamic config: Traefik reloads it on save. Servers set up earlier need one Apply to start watching dynamic/.';
    }
    return 'Traefik only watches dynamic/ for dynamic config, so this file is not loaded on its own.';
}

export default function Infra({
    servers,
    selectedServerId,
    hostDir,
    containerDir,
}: {
    servers: ServerItem[];
    selectedServerId: number | null;
    hostDir: string;
    containerDir: string;
}) {
    const selectedServer = useMemo(
        () => servers.find((s) => s.id === selectedServerId) ?? servers[0] ?? null,
        [servers, selectedServerId],
    );

    const [isHealthy, setIsHealthy] = useState<boolean>(selectedServer?.proxy_status === 'running');
    const [isCheckingHealth, setIsCheckingHealth] = useState(false);

    const [fileTree, setFileTree] = useState<TraefikFileTreeNode[]>([]);
    const [isFilesLoading, setIsFilesLoading] = useState(false);
    const [tabs, setTabs] = useState<OpenFile[]>([]);
    const [activePath, setActivePath] = useState<string | null>(null);
    const [restartRequired, setRestartRequired] = useState(false);

    const [searchFilter, setSearchFilter] = useState('');
    const [selectedEntry, setSelectedEntry] = useState<string | null>(null);
    const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(new Set());
    const [draft, setDraft] = useState<Draft | null>(null);
    const [isExpanded, setIsExpanded] = useState(false);
    const [isDiffOpen, setIsDiffOpen] = useState(false);
    const [isLogsOpen, setIsLogsOpen] = useState(false);
    const [isSaving, setIsSaving] = useState(false);
    const [pendingAction, setPendingAction] = useState<'restart' | 'apply' | null>(null);
    const [confirmRequest, setConfirmRequest] = useState<ConfirmRequest | null>(null);

    // Every load gets a new tab id, so a response for a closed or reloaded tab changes nothing.
    const lastTabId = useRef(0);
    const openServerId = useRef(selectedServer?.id);

    const file = tabs.find((tab) => tab.path === activePath) ?? null;
    const isDirty = file !== null && isModified(file);
    const hasUnsaved = tabs.some(isModified);
    const dirtyRef = useRef(hasUnsaved);
    const tabsRef = useRef(tabs);
    useEffect(() => {
        dirtyRef.current = hasUnsaved;
        tabsRef.current = tabs;
    }, [hasUnsaved, tabs]);

    const patchTab = (id: number, patch: Partial<OpenFile>) =>
        setTabs((open) => open.map((tab) => (tab.id === id ? { ...tab, ...patch } : tab)));

    const putTab = (next: OpenFile) => {
        setTabs((open) =>
            open.some((tab) => tab.path === next.path)
                ? open.map((tab) => (tab.path === next.path ? next : tab))
                : [...open, next],
        );
    };

    const closeTab = (closing: OpenFile) => {
        if (isModified(closing)) {
            setConfirmRequest({
                title: 'Discard changes?',
                message: `Your unsaved changes to ${closing.path} will be lost.`,
                confirmLabel: 'Discard',
                destructive: true,
                onConfirm: () => removeTab(closing),
            });
            return;
        }
        removeTab(closing);
    };

    const removeTab = (closing: OpenFile) => {
        const index = tabs.findIndex((tab) => tab.id === closing.id);
        const rest = tabs.filter((tab) => tab.id !== closing.id);
        setTabs(rest);
        if (closing.path === activePath) setActivePath(rest[Math.min(index, rest.length - 1)]?.path ?? null);
    };

    useEffect(() => {
        const removeListener = router.on('before', (event) => {
            const { method, prefetch } = event.detail.visit;
            if (method === 'get' && !prefetch && dirtyRef.current) {
                const { url } = event.detail.visit;
                setConfirmRequest({
                    title: 'Discard changes?',
                    message: 'You have unsaved editor changes that will be lost if you leave this page.',
                    confirmLabel: 'Discard and leave',
                    destructive: true,
                    onConfirm: () => {
                        dirtyRef.current = false;
                        router.visit(url.href);
                    },
                });
                return false;
            }
        });
        const warn = (event: BeforeUnloadEvent) => {
            if (dirtyRef.current) event.preventDefault();
        };
        window.addEventListener('beforeunload', warn);
        return () => {
            removeListener();
            window.removeEventListener('beforeunload', warn);
        };
    }, []);

    const statusHttp = useHttp<Record<string, never>, ProxyStatusReport>({});
    const filesHttp = useHttp<Record<string, never>, { files: TraefikFileTreeNode[] }>({});
    const contentHttp = useHttp<Record<string, never>, TraefikFileContent>({});
    const saveHttp = useHttp<
        { path: string; content: string; skip_validation: boolean },
        { ok: boolean; path: string }
    >({ path: '', content: '', skip_validation: false });
    const createFileHttp = useHttp<{ path: string; content: string }, { ok: boolean; path: string }>({
        path: '',
        content: '',
    });
    const deleteHttp = useHttp<Record<string, never>, { ok: boolean; path: string }>({});
    const createFolderHttp = useHttp<{ path: string }, { ok: boolean; path: string }>({ path: '' });

    const loadFileContent = (serverId: number, path: string) => {
        const id = ++lastTabId.current;
        const fail = (error: string) => {
            patchTab(id, { state: 'error', error });
            toast.error(error);
        };

        putTab({
            id,
            path,
            state: 'loading',
            original: '',
            content: '',
            readOnly: true,
            locked: true,
            skipValidation: false,
        });
        contentHttp
            .get(`/infra/servers/${serverId}/files/content?path=${encodeURIComponent(path)}`, {
                onSuccess: (res) => {
                    const loaded = res as TraefikFileContent;
                    patchTab(id, {
                        state: 'ready',
                        original: loaded.content,
                        content: loaded.content,
                        readOnly: loaded.is_readonly,
                    });
                },
                onError: (errors) => fail(firstError(errors, `Failed to load ${path}.`)),
            })
            .catch(() => fail(`Failed to load ${path}.`));
    };

    const showFile = (path: string) => {
        setActivePath(path);
        setSelectedEntry(path);
    };

    const openFile = (serverId: number, path: string) => {
        showFile(path);
        const open = tabs.find((tab) => tab.path === path);
        if (!open || open.state === 'error') loadFileContent(serverId, path);
    };

    const loadFiles = (serverId: number, autoSelectFirst = false) => {
        const openedAt = lastTabId.current;
        setIsFilesLoading(true);
        filesHttp
            .get(`/infra/servers/${serverId}/files`, {
                onSuccess: (res) => {
                    const nodes = (res as { files: TraefikFileTreeNode[] }).files ?? [];
                    setFileTree(nodes);
                    setIsFilesLoading(false);
                    const first = flattenFiles(nodes)[0];
                    if (autoSelectFirst && first && openedAt === lastTabId.current) {
                        showFile(first.relative_path);
                        loadFileContent(serverId, first.relative_path);
                    }
                },
                onError: (errors) => {
                    setIsFilesLoading(false);
                    toast.error(firstError(errors, 'Failed to list Traefik files.'));
                },
            })
            .catch(() => {
                setIsFilesLoading(false);
                toast.error('Failed to list Traefik files.');
            });
    };

    const checkHealth = () => {
        if (!selectedServer) return;
        setIsCheckingHealth(true);
        statusHttp
            .get(`/infra/servers/${selectedServer.id}/status`, {
                onSuccess: (report) => {
                    setIsHealthy((report as ProxyStatusReport).status === 'running');
                    setIsCheckingHealth(false);
                },
                onError: (errors) => {
                    setIsHealthy(false);
                    setIsCheckingHealth(false);
                    toast.error(firstError(errors, 'Failed to check Traefik health.'));
                },
            })
            .catch(() => {
                setIsHealthy(false);
                setIsCheckingHealth(false);
            });
    };

    useEffect(() => {
        setIsHealthy(selectedServer?.proxy_status === 'running');
    }, [selectedServer?.id, selectedServer?.proxy_status]);

    useEffect(() => {
        if (!selectedServer) return;
        openServerId.current = selectedServer.id;
        setTabs([]);
        setActivePath(null);
        setFileTree([]);
        setSelectedEntry(null);
        setCollapsed(new Set());
        setDraft(null);
        setRestartRequired(false);
        loadFiles(selectedServer.id, true);
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [selectedServer?.id]);

    useEffect(() => {
        if (!isExpanded || isDiffOpen || isLogsOpen) return;
        const leave = (event: KeyboardEvent) => {
            // The editor and the new-file input claim Esc for themselves first.
            if (event.key === 'Escape' && !event.defaultPrevented) setIsExpanded(false);
        };
        window.addEventListener('keydown', leave);
        return () => window.removeEventListener('keydown', leave);
    }, [isExpanded, isDiffOpen, isLogsOpen]);

    const handleSelectFile = (path: string) => {
        if (selectedServer) openFile(selectedServer.id, path);
    };

    const expand = (paths: string[]) =>
        setCollapsed((closed) => new Set([...closed].filter((path) => !paths.includes(path))));

    const toggleFolder = (path: string) => {
        setSelectedEntry(path);
        setCollapsed((closed) => {
            const next = new Set(closed);
            if (!next.delete(path)) next.add(path);
            return next;
        });
    };

    const startNew = (parent: string, kind: EntryKind) => {
        setSearchFilter('');
        expand(ancestorsOf(parent));
        setDraft({ parent, kind });
    };

    // Like VS Code, the header buttons create next to the selection. Traefik only loads dynamic/, so
    // that is the default rather than the root.
    const startNewAtSelection = (kind: EntryKind) => {
        const node = selectedEntry ? findNode(fileTree, selectedEntry) : undefined;
        if (node?.node_type === 'directory') startNew(node.relative_path, kind);
        else startNew(node && node.relative_path !== STATIC_CONFIG ? parentOf(node.relative_path) : 'dynamic', kind);
    };

    /** Resolves to the message to show under the input, or null once the entry exists. */
    const createEntry = (path: string, kind: EntryKind): Promise<string | null> => {
        const serverId = selectedServer!.id;
        const fallback = `Failed to create ${path}.`;

        return new Promise((resolve) => {
            const options = {
                onSuccess: () => {
                    resolve(null);
                    if (serverId !== openServerId.current) return;
                    setDraft(null);
                    expand(ancestorsOf(path));
                    setFileTree((nodes) => insertNode(nodes, path, kind));
                    if (kind === 'file') {
                        putTab({
                            id: ++lastTabId.current,
                            path,
                            state: 'ready',
                            original: NEW_FILE_TEMPLATE,
                            content: NEW_FILE_TEMPLATE,
                            readOnly: false,
                            locked: false,
                            skipValidation: false,
                        });
                        showFile(path);
                    } else {
                        setSelectedEntry(path);
                    }
                    loadFiles(serverId);
                },
                onError: (errors: Record<string, string>) => resolve(firstError(errors, fallback)),
            };

            let request: Promise<unknown>;
            if (kind === 'file') {
                createFileHttp.transform(() => ({ path, content: NEW_FILE_TEMPLATE }));
                request = createFileHttp.post(`/infra/servers/${serverId}/files`, options);
            } else {
                createFolderHttp.transform(() => ({ path }));
                request = createFolderHttp.post(`/infra/servers/${serverId}/files/directories`, options);
            }
            request.catch(() => resolve(fallback));
        });
    };

    const handleSave = () => {
        if (!selectedServer || !file || !isDirty || file.readOnly || isSaving) return;
        const { id, path, content, skipValidation } = file;
        const fail = (message: string) => {
            setIsSaving(false);
            toast.error(message);
        };

        setIsSaving(true);
        saveHttp.transform(() => ({
            path,
            content,
            skip_validation: skipValidation,
        }));
        saveHttp
            .put(`/infra/servers/${selectedServer.id}/files/content`, {
                onSuccess: () => {
                    setIsSaving(false);
                    toast.success(`Saved ${path}`);
                    if (path === STATIC_CONFIG) setRestartRequired(true);
                    patchTab(id, { original: content });
                    if (selectedServer.id !== openServerId.current) return;
                    loadFiles(selectedServer.id);
                },
                onError: (errors) => fail(firstError(errors, `Failed to save ${path}.`)),
            })
            .catch(() => fail(`Failed to save ${path}.`));
    };

    const requestDelete = () => {
        if (!selectedServer || !file || file.readOnly || file.path === STATIC_CONFIG) return;
        const { id, path } = file;
        const server = selectedServer;
        const fail = (message: string) => toast.error(message);
        setConfirmRequest({
            title: `Delete ${path}?`,
            message: `${path} is removed from ${server.name}. Traefik stops serving any routes it defines.`,
            confirmLabel: 'Delete',
            destructive: true,
            onConfirm: () => {
                deleteHttp
                    .delete(`/infra/servers/${server.id}/files/content?path=${encodeURIComponent(path)}`, {
                        onSuccess: () => {
                            toast.success(`Deleted ${path}`);
                            const open = tabs.find((tab) => tab.id === id);
                            if (open) removeTab(open);
                            if (server.id === openServerId.current) loadFiles(server.id);
                        },
                        onError: (errors) => fail(firstError(errors, `Failed to delete ${path}.`)),
                    })
                    .catch(() => fail(`Failed to delete ${path}.`));
            },
        });
    };

    const runProxyAction = (action: 'restart' | 'apply') => {
        if (!selectedServer) return;
        const unsaved = dirtyRef.current ? ' Unsaved editor changes are not included.' : '';
        const question =
            action === 'restart'
                ? `Restart Traefik on ${selectedServer.name}? Traffic is interrupted briefly.${unsaved}`
                : `Apply Traefik on ${selectedServer.name}? The container is recreated and traefik.yml is rewritten from the last saved version, or the default template if none was saved here. The old file is kept as traefik.yml.bak.${unsaved}`;
        setConfirmRequest({
            title: action === 'restart' ? 'Restart Traefik?' : 'Apply Traefik?',
            message: question,
            confirmLabel: action === 'restart' ? 'Restart' : 'Apply',
            onConfirm: () => submitProxyAction(action, selectedServer),
        });
    };

    const submitProxyAction = (action: 'restart' | 'apply', selectedServer: ServerItem) => {
        const data =
            action === 'apply'
                ? {
                      acme_email: selectedServer.proxy_acme_email,
                      https_enabled: selectedServer.proxy_https_enabled,
                      http_redirect: selectedServer.proxy_http_redirect,
                  }
                : {};
        setPendingAction(action);
        router.post(`/infra/servers/${selectedServer.id}/${action}`, data, {
            preserveScroll: true,
            preserveState: true,
            onSuccess: (page) => {
                // The handler redirects either way and reports failure in the flashed status.
                const { status } = page.props;
                if (typeof status === 'string' && /failed/i.test(status)) return;
                setRestartRequired(false);
                if (action === 'apply') {
                    loadFiles(selectedServer.id);
                    tabsRef.current
                        .filter((tab) => tab.state === 'ready' && !isModified(tab))
                        .forEach((tab) => loadFileContent(selectedServer.id, tab.path));
                }
            },
            onFinish: () => setPendingAction(null),
        });
    };

    const tabLabels = useMemo(
        () =>
            new Map(
                flattenFiles(fileTree).flatMap((node) =>
                    node.display_name ? [[node.relative_path, node.display_name] as const] : [],
                ),
            ),
        [fileTree],
    );
    const filteredTree = useMemo(() => filterTreeNodes(fileTree, searchFilter), [fileTree, searchFilter]);

    const draftInput = (level: number) =>
        draft && (
            <NewEntryInput
                key={`${draft.kind}:${draft.parent}`}
                draft={draft}
                tree={fileTree}
                level={level}
                onCreate={createEntry}
                onCancel={() => setDraft(null)}
            />
        );
    const treeControls: TreeControls = {
        selected: selectedEntry,
        collapsed,
        draft,
        draftInput,
        onSelectFile: handleSelectFile,
        onToggleFolder: toggleFolder,
        onNew: startNew,
    };
    // The default target is missing on a server that was never applied, so the input goes on top.
    const isDraftAtTop = draft !== null && !findNode(fileTree, draft.parent);

    return (
        <div
            className={
                isExpanded
                    ? 'fixed inset-0 z-50 flex flex-col gap-2 overflow-auto bg-background p-3'
                    : 'flex h-full min-h-0 flex-col gap-4'
            }
        >
            <Head title="Traefik Configuration" />

            {!isExpanded && (
                <SectionHeader
                    title="Traefik File System"
                    description={`Manage all the files and directories in '${hostDir}'.`}
                />
            )}

            {!selectedServer ? (
                <div className="rounded-xl border border-border bg-card p-8 text-center">
                    <ServerIcon className="mx-auto size-8 text-muted-foreground" />
                    <h3 className="mt-3 text-sm font-medium text-foreground">No servers configured</h3>
                    <p className="mt-1 text-xs text-muted-foreground">
                        Add a remote server first to inspect and edit Traefik configuration files.
                    </p>
                    <Link
                        href="/servers"
                        className="mt-4 inline-flex h-8 items-center rounded-md bg-primary px-3 text-xs font-medium text-primary-foreground transition-colors hover:bg-primary/90"
                    >
                        Go to Remote Servers
                    </Link>
                </div>
            ) : (
                <>
                    {restartRequired && (
                        <div
                            role="status"
                            className="flex shrink-0 flex-wrap items-center justify-between gap-2 rounded-xl border border-primary/30 bg-primary/10 px-3.5 py-2 text-xs"
                        >
                            <span>traefik.yml was saved. Restart Traefik to load it.</span>
                            <Button
                                type="button"
                                size="sm"
                                onClick={() => runProxyAction('restart')}
                                disabled={pendingAction !== null}
                                className="h-7 text-xs"
                            >
                                Restart now
                            </Button>
                        </div>
                    )}

                    <div className="flex min-h-[540px] flex-1 flex-col overflow-hidden rounded-xl border border-border/60 bg-card lg:flex-row">
                        <div className="flex w-full shrink-0 flex-col border-b border-border/60 bg-muted/30 lg:w-64 lg:border-r lg:border-b-0">
                            <div className="flex h-9 shrink-0 items-stretch border-b border-border/60 bg-muted/30">
                                <SearchSelect
                                    variant="toolbar"
                                    className="h-full min-w-0 flex-1 justify-between rounded-none border-0 bg-transparent pr-2 pl-3 text-xs hover:bg-muted/60 [&>span:nth-child(2)]:max-w-none [&>span:nth-child(2)]:min-w-0 [&>span:nth-child(2)]:flex-1 [&>span:nth-child(2)]:text-left"
                                    aria-label="Server"
                                    searchable
                                    searchPlaceholder="Search servers…"
                                    placeholder="Select server"
                                    value={String(selectedServer.id)}
                                    onValueChange={(val) =>
                                        router.get('/infra', { server: val }, { preserveScroll: true })
                                    }
                                    options={servers.map((srv) => ({
                                        value: String(srv.id),
                                        label: srv.name,
                                        detail: srv.host,
                                        icon: <ServerOptionIcon server={srv} />,
                                    }))}
                                />
                                <button
                                    type="button"
                                    onClick={checkHealth}
                                    disabled={isCheckingHealth}
                                    title={`Traefik ${isCheckingHealth ? 'checking' : isHealthy ? 'healthy' : 'offline'} — click to re-check`}
                                    aria-label="Check Traefik health status"
                                    className="flex w-9 shrink-0 cursor-pointer items-center justify-center border-l border-border/60 transition-colors hover:bg-muted/60"
                                >
                                    {isCheckingHealth ? (
                                        <RefreshCw className="size-3 animate-spin text-muted-foreground" />
                                    ) : (
                                        <span
                                            className={`size-2 rounded-full ${isHealthy ? 'animate-pulse bg-emerald-500' : 'bg-rose-500'}`}
                                        />
                                    )}
                                </button>
                            </div>
                            <div className="flex shrink-0 items-center gap-1 px-2 py-2">
                                <input
                                    type="text"
                                    value={searchFilter}
                                    onChange={(e) => setSearchFilter(e.target.value)}
                                    placeholder="Filter files..."
                                    aria-label="Filter files"
                                    className="h-7 min-w-0 flex-1 rounded-md border border-border/60 bg-background px-2 text-xs placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                                />
                                <div className="flex items-center gap-0.5">
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="icon"
                                        onClick={() => startNewAtSelection('file')}
                                        disabled={isFilesLoading && fileTree.length === 0}
                                        title="New File"
                                        aria-label="New File"
                                        className="size-6"
                                    >
                                        <FilePlus className="size-3.5" />
                                    </Button>
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="icon"
                                        onClick={() => startNewAtSelection('directory')}
                                        disabled={isFilesLoading && fileTree.length === 0}
                                        title="New Folder"
                                        aria-label="New Folder"
                                        className="size-6"
                                    >
                                        <FolderPlus className="size-3.5" />
                                    </Button>
                                    <Button
                                        type="button"
                                        variant="ghost"
                                        size="icon"
                                        onClick={() => loadFiles(selectedServer.id, false)}
                                        disabled={isFilesLoading}
                                        title="Refresh File List"
                                        className="size-6"
                                    >
                                        <RefreshCw className={`size-3.5 ${isFilesLoading ? 'animate-spin' : ''}`} />
                                    </Button>
                                </div>
                            </div>

                            <div className="group flex h-6 shrink-0 items-center justify-between pl-3.5">
                                <span className="text-[11px] font-medium tracking-wider text-muted-foreground uppercase">
                                    Traefik
                                </span>
                                <div className="hidden group-focus-within:block group-hover:block pointer-coarse:block">
                                    <NewEntryButtons folder="" onNew={startNew} />
                                </div>
                            </div>
                            <div className="flex max-h-[300px] min-h-[140px] flex-1 flex-col overflow-auto lg:max-h-none">
                                {isDraftAtTop && draftInput(0)}
                                {isFilesLoading && fileTree.length === 0 ? (
                                    <div className="flex items-center justify-center gap-2 py-8 font-mono text-xs text-muted-foreground">
                                        <RefreshCw className="size-3.5 animate-spin" /> Loading files...
                                    </div>
                                ) : filteredTree.length === 0 ? (
                                    !draft && (
                                        <div className="py-8 text-center text-xs text-muted-foreground">
                                            No configuration files found.
                                        </div>
                                    )
                                ) : (
                                    filteredTree.map((item) => (
                                        <TreeNode key={item.relative_path} item={item} controls={treeControls} />
                                    ))
                                )}
                            </div>
                        </div>

                        <div className="flex min-h-[450px] min-w-0 flex-1 flex-col overflow-hidden">
                            <EditorTabs
                                labels={tabLabels}
                                tabs={tabs}
                                activePath={activePath}
                                onSelect={showFile}
                                onClose={closeTab}
                                trailing={
                                    <>
                                        {file?.state === 'ready' && !file.readOnly && (
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="icon"
                                                onClick={() => patchTab(file.id, { locked: !file.locked })}
                                                aria-label={file.locked ? 'Unlock file' : 'Lock file'}
                                                title={file.locked ? 'Unlock file' : 'Lock file'}
                                                className="size-7 rounded-md text-muted-foreground hover:text-foreground"
                                            >
                                                {file.locked ? (
                                                    <Lock className="size-3.5 text-amber-700 dark:text-amber-400" />
                                                ) : (
                                                    <LockOpen className="size-3.5 text-emerald-700 dark:text-emerald-400" />
                                                )}
                                            </Button>
                                        )}
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="icon"
                                            onClick={() => setIsExpanded((expanded) => !expanded)}
                                            aria-pressed={isExpanded}
                                            aria-label={isExpanded ? 'Exit fullscreen' : 'Expand'}
                                            title={isExpanded ? 'Exit fullscreen (Esc)' : 'Expand to fullscreen'}
                                            className="size-7 rounded-md text-muted-foreground hover:text-foreground"
                                        >
                                            {isExpanded ? (
                                                <Minimize2 className="size-3.5" />
                                            ) : (
                                                <Maximize2 className="size-3.5" />
                                            )}
                                        </Button>
                                        <DropdownMenu>
                                            <DropdownMenuTrigger
                                                render={
                                                    <Button
                                                        type="button"
                                                        variant="ghost"
                                                        size="icon"
                                                        aria-label="More actions"
                                                        title="More actions"
                                                        className="size-7 rounded-md text-muted-foreground hover:text-foreground"
                                                    >
                                                        <MoreVertical className="size-3.5" />
                                                    </Button>
                                                }
                                            />
                                            <DropdownMenuContent align="end" className="min-w-56">
                                                {file?.state === 'ready' && !file.readOnly && (
                                                    <DropdownMenuItem
                                                        onClick={() =>
                                                            patchTab(file.id, {
                                                                skipValidation: !file.skipValidation,
                                                            })
                                                        }
                                                    >
                                                        <Checkbox
                                                            checked={file.skipValidation}
                                                            onCheckedChange={() => undefined}
                                                        />{' '}
                                                        Skip YAML validation
                                                    </DropdownMenuItem>
                                                )}
                                                <DropdownMenuItem
                                                    disabled={file?.state !== 'ready'}
                                                    onClick={() => setIsDiffOpen(true)}
                                                >
                                                    <GitCompare /> View diff
                                                </DropdownMenuItem>
                                                <DropdownMenuItem
                                                    disabled={pendingAction !== null || isSaving}
                                                    onClick={() => runProxyAction('restart')}
                                                >
                                                    <RotateCw /> Restart Traefik
                                                </DropdownMenuItem>
                                                <DropdownMenuSeparator />
                                                <DropdownMenuItem onClick={() => setIsLogsOpen(true)}>
                                                    <ScrollText /> View logs
                                                </DropdownMenuItem>
                                                {file?.state === 'ready' && (
                                                    <>
                                                        {!file.readOnly && file.path !== STATIC_CONFIG && (
                                                            <DropdownMenuItem
                                                                variant="destructive"
                                                                disabled={isSaving}
                                                                onClick={requestDelete}
                                                            >
                                                                <Trash2 /> Delete file
                                                            </DropdownMenuItem>
                                                        )}
                                                        <p className="max-w-64 px-2 py-1.5 text-[11px] text-muted-foreground">
                                                            {configHint(file.path)}
                                                        </p>
                                                        <DropdownMenuItem
                                                            onClick={() => copyPath('Host', `${hostDir}/${file.path}`)}
                                                        >
                                                            <Copy /> Copy host path
                                                        </DropdownMenuItem>
                                                        <DropdownMenuItem
                                                            onClick={() =>
                                                                copyPath('Container', `${containerDir}/${file.path}`)
                                                            }
                                                        >
                                                            <Copy /> Copy container path
                                                        </DropdownMenuItem>
                                                    </>
                                                )}
                                            </DropdownMenuContent>
                                        </DropdownMenu>
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="icon"
                                            onClick={() => runProxyAction('apply')}
                                            disabled={pendingAction !== null || isSaving}
                                            aria-label="Apply and recreate Traefik container"
                                            title="Apply & recreate Traefik container"
                                            className="size-7 rounded-md text-muted-foreground hover:text-foreground"
                                        >
                                            {pendingAction === 'apply' ? (
                                                <RefreshCw className="size-3.5 animate-spin" />
                                            ) : (
                                                <Rocket className="size-3.5" />
                                            )}
                                        </Button>
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="icon"
                                            onClick={handleSave}
                                            disabled={isSaving || !isDirty || file?.readOnly}
                                            aria-label="Save file"
                                            title="Save file (⌘S)"
                                            className={
                                                isDirty
                                                    ? 'size-7 rounded-md border border-border bg-muted/60 text-foreground hover:bg-muted'
                                                    : 'size-7 rounded-md text-muted-foreground hover:text-foreground'
                                            }
                                        >
                                            {isSaving ? (
                                                <RefreshCw className="size-3.5 animate-spin" />
                                            ) : (
                                                <Check className="size-3.5" />
                                            )}
                                        </Button>
                                    </>
                                }
                            />
                            {!file && (
                                <div className="flex flex-1 flex-col items-center justify-center gap-3 p-12 text-center">
                                    <FileCode className="size-12 text-muted-foreground/30" />
                                    <p className="text-xs text-muted-foreground">
                                        Open a file from the Explorer to inspect or edit it.
                                    </p>
                                </div>
                            )}
                            {file?.state === 'loading' && (
                                <div className="flex flex-1 items-center justify-center font-mono text-xs text-muted-foreground">
                                    Loading file content...
                                </div>
                            )}
                            {file?.state === 'error' && (
                                <div
                                    role="alert"
                                    className="flex flex-1 flex-col items-center justify-center gap-3 p-8 text-center"
                                >
                                    <TriangleAlert className="size-6 text-rose-700 dark:text-rose-400" />
                                    <p className="text-xs break-all text-muted-foreground">{file.error}</p>
                                    <Button
                                        type="button"
                                        variant="outline"
                                        size="sm"
                                        onClick={() => loadFileContent(selectedServer.id, file.path)}
                                    >
                                        Retry
                                    </Button>
                                </div>
                            )}
                            {/* Background tabs stay mounted to keep their undo history, cursor and scroll. */}
                            {tabs
                                .filter((tab) => tab.state === 'ready')
                                .map((tab) => (
                                    <div
                                        key={tab.id}
                                        className={tab.path === activePath ? 'relative min-h-0 flex-1' : 'hidden'}
                                    >
                                        <YamlCodeEditor
                                            value={tab.content}
                                            onChange={(content) => patchTab(tab.id, { content })}
                                            onSave={handleSave}
                                            readOnly={tab.readOnly || tab.locked}
                                            readOnlyHint={
                                                tab.readOnly
                                                    ? 'Read-only file. It is managed by OpenOxide and cannot be edited here.'
                                                    : 'File is locked. Unlock it from the toolbar to edit.'
                                            }
                                            lint={!tab.skipValidation && /\.ya?ml$/.test(tab.path)}
                                            placeholder="# Empty YAML configuration"
                                            className="absolute inset-0 min-h-0"
                                            status={
                                                <span
                                                    className="flex items-center gap-1"
                                                    title={
                                                        tab.readOnly
                                                            ? 'Read-only file managed by OpenOxide'
                                                            : tab.locked
                                                              ? 'Locked. Unlock it from the toolbar to edit'
                                                              : 'Editable'
                                                    }
                                                >
                                                    {tab.readOnly || tab.locked ? (
                                                        <Lock className="size-3" />
                                                    ) : (
                                                        <LockOpen className="size-3" />
                                                    )}
                                                    {tab.readOnly ? 'Read-only' : tab.locked ? 'Locked' : 'Unlocked'}
                                                </span>
                                            }
                                        />
                                    </div>
                                ))}
                        </div>
                    </div>

                    <ConfirmDialog request={confirmRequest} onClose={() => setConfirmRequest(null)} />

                    {isDiffOpen && file?.state === 'ready' && (
                        <TraefikDiffModal
                            onClose={() => setIsDiffOpen(false)}
                            path={`${hostDir}/${file.path}`}
                            original={file.original}
                            modified={file.content}
                        />
                    )}
                    {isLogsOpen && (
                        <TraefikLogsModal
                            serverId={selectedServer.id}
                            serverName={selectedServer.name}
                            onClose={() => setIsLogsOpen(false)}
                        />
                    )}
                </>
            )}
        </div>
    );
}
