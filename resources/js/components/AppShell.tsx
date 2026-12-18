import { AccountSheet } from './account/AccountSheet';
import type { AccountUser } from './account/AccountForms';
import { UserAvatar } from './shared/UserAvatar';
import { Link, router, usePage } from '@inertiajs/react';
import {
    Activity,
    Bell,
    BookOpen,
    Bot,
    ChevronLeft,
    CircleCheckIcon,
    CircleHelp,
    ClipboardList,
    Clock,
    Database,
    FileKey,
    Folder,
    GitBranch,
    Globe,
    InfoIcon,
    Layers,
    KeyRound,
    Loader2Icon,
    Lock,
    PanelLeft,
    PanelLeftClose,
    PanelLeftOpen,
    LogOut,
    MessageSquare,
    OctagonXIcon,
    Package,
    Rocket,
    Server,
    Tags,
    TriangleAlertIcon,
    User,
} from 'lucide-react';
import { type ComponentType, Fragment, type ReactNode, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { Toaster } from 'sonner';
import { useDashboardPresence } from '../hooks/useDashboardPresence';
import { DashboardRealtimeConnected, useDashboardRealtime } from '../hooks/useDashboardRealtime';
import { type SidebarContext, usePageContext } from '../lib/pageContextNav';
import { dismissToast, toast } from '../lib/toast';
import { Logo } from './Logo';
import { NotificationInbox } from './NotificationInbox';
import { ModeToggle, PaletteMenu, useDarkMode } from './ThemeMenu';
import { type AppVersion, SidebarVersion } from './update/SidebarVersion';
import { UpdateSheet } from './update/UpdateSheet';
import { useSystemUpdate } from './update/useSystemUpdate';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from './ui/dropdown';
import { Sheet, SheetContent, SheetTitle } from './ui/sheet';

interface SharedProps {
    [key: string]: unknown;
    status?: string | null;
    appVersion?: AppVersion;
    auth?: {
        user?: AccountUser | null;
        isPanelAdmin?: boolean;
    };
}

interface NavItem {
    label: string;
    href: string;
    icon: ComponentType<{ className?: string; strokeWidth?: number }>;
    disabled?: boolean;
    /** Shown only to the installation's owner. */
    ownerOnly?: boolean;
}

interface NavGroup {
    id: string;
    title?: string;
    items: NavItem[];
}

const GROUPS: NavGroup[] = [
    {
        id: 'workspace',
        items: [
            { label: 'Projects', href: '/projects', icon: Folder },
            { label: 'Deployments', href: '/deployments', icon: Rocket },
            { label: 'Schedules', href: '/schedules', icon: Clock },
        ],
    },
    {
        id: 'infrastructure',
        title: 'Infrastructure',
        items: [
            { label: 'Remote Servers', href: '/servers', icon: Server },
            { label: 'Swarm', href: '/swarm', icon: Layers },
            { label: 'Traefik File System', href: '/infra', icon: Activity },
            { label: 'Registry', href: '/registries', icon: Package },
            { label: 'Certificates', href: '/certificates', icon: FileKey },
            { label: 'DNS Providers', href: '/dns-providers', icon: Globe },
            { label: 'S3 Destinations', href: '/destinations', icon: Database },
        ],
    },
    {
        id: 'integrations',
        title: 'Integrations',
        items: [
            { label: 'SSH Keys', href: '/ssh-keys', icon: KeyRound },
            { label: 'Git Providers', href: '/git-providers', icon: GitBranch },
            { label: 'Vault Providers', href: '/vault-providers', icon: Lock },
            { label: 'AI Providers', href: '/ai', icon: Bot, disabled: true },
            { label: 'Notifications', href: '/notification-channels', icon: Bell },
        ],
    },
    {
        id: 'organize',
        title: 'Organize & Audit',
        items: [
            { label: 'Tags', href: '/tags', icon: Tags },
            { label: 'Audit Log', href: '/audit-logs', icon: ClipboardList },
        ],
    },
    ...(import.meta.env.DEV
        ? [{ id: 'dev', title: 'Development', items: [{ label: 'SQLite Studio', href: '/dev/db', icon: Database }] }]
        : []),
];

const isActivePath = (currentPath: string, href: string) => currentPath === href || currentPath.startsWith(`${href}/`);

const SIDEBAR_KEY = 'openoxide.sidebarCollapsed';

const SEARCH_SELECTOR = 'input[data-page-search]';

function focusPageSearch() {
    document.querySelector<HTMLInputElement>(SEARCH_SELECTOR)?.focus();
}

const REPOSITORY = 'https://github.com/ananddub/openoxide';

const HELP_LINKS = [
    { label: 'Documentation', href: `${REPOSITORY}#readme`, icon: BookOpen },
    { label: 'Support', href: `${REPOSITORY}/issues`, icon: CircleHelp },
    { label: 'Feedback', href: `${REPOSITORY}/issues/new`, icon: MessageSquare },
];

const ITEM_BASE =
    'group/item relative flex h-8 items-center gap-2.5 rounded-md px-2 text-[13px] font-normal outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring/40';

const COLLAPSED_ITEM = 'justify-center gap-0 px-0';

function NavLink({
    item,
    active,
    onNavigate,
    collapsed,
}: {
    item: NavItem;
    active: boolean;
    onNavigate?: () => void;
    collapsed?: boolean;
}) {
    const Icon = item.icon;
    if (item.disabled) {
        return (
            <div
                aria-disabled="true"
                title={collapsed ? `${item.label} (coming soon)` : 'Coming soon'}
                className={`${ITEM_BASE} ${collapsed ? COLLAPSED_ITEM : ''} cursor-not-allowed text-muted-foreground opacity-45 select-none`}
            >
                <Icon className="size-4 shrink-0" strokeWidth={1.7} />
                {!collapsed && <span className="flex-1 truncate">{item.label}</span>}
                {!collapsed && (
                    <span className="rounded bg-foreground/[0.06] px-1.5 py-0.5 text-[10px] font-medium">Soon</span>
                )}
            </div>
        );
    }
    return (
        <Link
            prefetch
            href={item.href}
            onClick={onNavigate}
            aria-current={active ? 'page' : undefined}
            title={collapsed ? item.label : undefined}
            aria-label={collapsed ? item.label : undefined}
            className={`${ITEM_BASE} ${collapsed ? COLLAPSED_ITEM : ''} ${
                active ? 'font-medium text-foreground' : 'text-muted-foreground hover:text-foreground'
            }`}
        >
            <Icon
                className={`size-4 shrink-0 transition-colors ${active ? 'text-foreground' : 'text-muted-foreground/80 group-hover/item:text-foreground'}`}
                strokeWidth={1.7}
            />
            {!collapsed && <span className="flex-1 truncate">{item.label}</span>}
        </Link>
    );
}

function NavGroupSection({
    group,
    currentPath,
    onNavigate,
    collapsed,
}: {
    group: NavGroup;
    currentPath: string;
    onNavigate?: () => void;
    collapsed?: boolean;
}) {
    const isPanelAdmin = usePage<SharedProps>().props.auth?.isPanelAdmin;
    return (
        <div className={collapsed ? 'px-2 pt-0 first:pt-3' : 'px-3 pt-5 first:pt-3'}>
            {group.title &&
                (collapsed ? (
                    <div aria-hidden="true" className="mx-auto my-2 h-px w-6 bg-sidebar-border" />
                ) : (
                    <h2 className="mb-1.5 px-2 text-[11px] font-medium tracking-wide text-muted-foreground">
                        {group.title}
                    </h2>
                ))}
            <div className="space-y-px">
                {group.items
                    .filter((item) => !item.ownerOnly || isPanelAdmin)
                    .map((item) => (
                        <NavLink
                            key={item.href}
                            item={item}
                            active={!item.disabled && isActivePath(currentPath, item.href)}
                            onNavigate={onNavigate}
                            collapsed={collapsed}
                        />
                    ))}
            </div>
        </div>
    );
}

// One pill slides between active items; it snaps (no transition) when the sidebar swaps context.
function useActivePill(contextKey: string, depKey: string, collapsed: boolean) {
    const ref = useRef<HTMLDivElement>(null);
    const pill = useRef<HTMLDivElement>(null);
    const lastContext = useRef(contextKey);
    useLayoutEffect(() => {
        const box = ref.current;
        const el = pill.current;
        if (!box || !el) return;
        const active = box.querySelector<HTMLElement>('[aria-current="page"]');
        if (!active) {
            el.style.opacity = '0';
            return;
        }
        const b = box.getBoundingClientRect();
        const a = active.getBoundingClientRect();
        const snap = lastContext.current !== contextKey || el.style.opacity !== '1';
        lastContext.current = contextKey;
        el.style.transition = snap ? 'none' : '';
        el.style.transform = `translate(${a.left - b.left}px, ${a.top - b.top}px)`;
        el.style.width = `${a.width}px`;
        el.style.height = `${a.height}px`;
        el.style.opacity = '1';
        if (snap) {
            void el.offsetWidth;
            el.style.transition = '';
        }
    }, [contextKey, depKey, collapsed]);
    return { ref, pill };
}

function SidebarPanel({
    currentPath,
    sidebarContext,
    onNavigate,
    collapsed = false,
    version,
    onOpenUpdates,
}: {
    currentPath: string;
    sidebarContext: SidebarContext | null;
    onNavigate?: () => void;
    collapsed?: boolean;
    version?: AppVersion;
    onOpenUpdates: () => void;
}) {
    const contextKey = sidebarContext ? 'context' : 'main';
    const { ref, pill } = useActivePill(contextKey, `${currentPath}|${sidebarContext?.active ?? ''}`, collapsed);
    const prevKey = useRef(contextKey);
    const direction = prevKey.current === contextKey ? 'none' : sidebarContext ? 'forward' : 'back';
    useEffect(() => {
        prevKey.current = contextKey;
    });
    return (
        <>
            <div className={`flex h-12 shrink-0 items-center ${collapsed ? 'justify-center px-2' : 'px-3'}`}>
                <Link
                    prefetch
                    href="/projects"
                    onClick={onNavigate}
                    aria-label="OpenOxide home"
                    className={`group flex min-w-0 items-center rounded-lg p-1 outline-none focus-visible:ring-2 focus-visible:ring-ring/40 ${collapsed ? 'justify-center' : 'flex-1 gap-2.5'}`}
                >
                    <Logo className="size-6 shrink-0 text-foreground transition-opacity duration-200 group-hover:opacity-80" />
                    {!collapsed && (
                        <span className="brand-shimmer truncate text-[15px] leading-none font-semibold tracking-[-0.03em] text-sidebar-foreground">
                            Open<span className="text-muted-foreground">Oxide</span>
                        </span>
                    )}
                </Link>
            </div>

            <div className="relative min-h-0 flex-1 overflow-hidden">
                <nav
                    aria-label="Main"
                    className={`h-full overflow-y-auto overscroll-contain pt-3 pb-6 ${collapsed ? 'no-scrollbar' : ''}`}
                >
                    <div ref={ref} key={contextKey} data-direction={direction} className="sidebar-swap relative">
                        <div
                            ref={pill}
                            aria-hidden="true"
                            className="sidebar-pill pointer-events-none absolute top-0 left-0 rounded-md bg-sidebar-accent opacity-0"
                        />
                        {sidebarContext ? (
                            <div className={`pt-3 ${collapsed ? 'px-2' : 'px-3'}`}>
                                <Link
                                    prefetch
                                    href={sidebarContext.backHref}
                                    onClick={onNavigate}
                                    aria-label={`Back — ${sidebarContext.label}`}
                                    title={collapsed ? `Back — ${sidebarContext.label}` : undefined}
                                    className={`group/item mb-2 flex h-8 w-full items-center rounded-md text-[13px] font-semibold text-foreground outline-none transition-colors focus-visible:ring-2 focus-visible:ring-ring/40 ${collapsed ? 'justify-center px-0' : 'gap-2.5 px-2'}`}
                                >
                                    <ChevronLeft
                                        className="size-4 shrink-0 text-muted-foreground transition-colors group-hover/item:text-foreground"
                                        strokeWidth={1.7}
                                    />
                                    {!collapsed && (
                                        <>
                                            <span className="min-w-0 flex-1 truncate text-center">
                                                {sidebarContext.label}
                                            </span>
                                            <span aria-hidden className="size-4 shrink-0" />
                                        </>
                                    )}
                                </Link>
                                <div className="space-y-px">
                                    {sidebarContext.items.map((item) => {
                                        const Icon = item.icon;
                                        const active = item.id === sidebarContext.active;
                                        return (
                                            <button
                                                key={item.id}
                                                type="button"
                                                aria-current={active ? 'page' : undefined}
                                                title={collapsed ? item.label : undefined}
                                                aria-label={collapsed ? item.label : undefined}
                                                onClick={() => {
                                                    sidebarContext.onSelect(item.id);
                                                    onNavigate?.();
                                                }}
                                                className={`${ITEM_BASE} w-full cursor-pointer ${collapsed ? COLLAPSED_ITEM : ''} ${
                                                    active
                                                        ? 'font-medium text-foreground'
                                                        : 'text-muted-foreground hover:text-foreground'
                                                }`}
                                            >
                                                <Icon
                                                    className={`size-4 shrink-0 transition-colors ${active ? 'text-foreground' : 'text-muted-foreground/80 group-hover/item:text-foreground'}`}
                                                    strokeWidth={1.7}
                                                />
                                                {!collapsed && (
                                                    <span className="min-w-0 flex-1 truncate text-left">
                                                        {item.label}
                                                    </span>
                                                )}
                                            </button>
                                        );
                                    })}
                                </div>
                            </div>
                        ) : (
                            GROUPS.map((group) => (
                                <NavGroupSection
                                    key={group.id}
                                    group={group}
                                    currentPath={currentPath}
                                    onNavigate={onNavigate}
                                    collapsed={collapsed}
                                />
                            ))
                        )}
                    </div>
                </nav>
                <div className="pointer-events-none absolute inset-x-0 bottom-0 h-6 bg-gradient-to-t from-sidebar to-transparent" />
            </div>
            {version && (
                <SidebarVersion
                    version={version}
                    collapsed={collapsed}
                    onOpen={() => {
                        onNavigate?.();
                        onOpenUpdates();
                    }}
                />
            )}
        </>
    );
}

export function AppShell({ title, actions, children }: { title?: string; actions?: ReactNode; children: ReactNode }) {
    const { url, props } = usePage<SharedProps>();
    const currentPath = url.split('?')[0];
    const resolvedTitle =
        title ??
        GROUPS.flatMap((g) => g.items).find((n) => isActivePath(currentPath, n.href))?.label ??
        (currentPath === '/account' || currentPath === '/settings' ? 'Account' : 'OpenOxide');
    const user = props.auth?.user;
    const realtimeConnected = useDashboardRealtime(user?.id);
    const onlineCount = useDashboardPresence(user?.id);
    const dark = useDarkMode();
    const pageContext = usePageContext();
    const sidebarContext: SidebarContext | null = pageContext && 'items' in pageContext ? pageContext : null;
    const [accountOpen, setAccountOpen] = useState(false);
    const version = props.appVersion;
    const update = useSystemUpdate(!!user && !!version);
    const [navOpen, setNavOpen] = useState(false);
    const [collapsed, setCollapsed] = useState(() => {
        try {
            return localStorage.getItem(SIDEBAR_KEY) === '1';
        } catch {
            return false;
        }
    });
    const toggleCollapsed = () => {
        setCollapsed((prev) => {
            try {
                localStorage.setItem(SIDEBAR_KEY, prev ? '0' : '1');
            } catch {
                // storage unavailable; keep in-memory state only
            }
            return !prev;
        });
    };
    const CollapseIcon = collapsed ? PanelLeftOpen : PanelLeftClose;
    const lastStatusRef = useRef<string | null>(null);

    // A new action may answer with the same message as the last one, which should show again.
    useEffect(
        () =>
            router.on('start', (event) => {
                if (event.detail.visit.method !== 'get') lastStatusRef.current = null;
            }),
        [],
    );

    useEffect(() => {
        const status = props.status;
        if (!status || status === lastStatusRef.current) return;
        lastStatusRef.current = status;
        if (/failed|error/i.test(status)) {
            toast.error(status);
        } else {
            toast.success(status);
        }
    }, [props]);

    useEffect(() => {
        const onKeyDown = (e: KeyboardEvent) => {
            if (!(e.metaKey || e.ctrlKey) || e.altKey || e.shiftKey || e.key.toLowerCase() !== 'k') return;
            e.preventDefault();
            focusPageSearch();
        };
        window.addEventListener('keydown', onKeyDown);
        return () => window.removeEventListener('keydown', onKeyDown);
    }, []);

    const logout = () => {
        router.post('/logout');
    };

    const displayName = user?.name || user?.email?.split('@')[0] || 'User';

    return (
        <div className="relative flex h-dvh overflow-clip bg-sidebar text-foreground">
            <aside
                className={`relative hidden min-h-0 shrink-0 flex-col bg-sidebar transition-[width] duration-200 ease-out md:flex ${collapsed ? 'w-14' : 'w-60'}`}
            >
                {/* Top workspace band: h-12 + border-b matching topbar */}
                <SidebarPanel
                    currentPath={currentPath}
                    sidebarContext={sidebarContext}
                    collapsed={collapsed}
                    version={version}
                    onOpenUpdates={() => update.setOpen(true)}
                />
            </aside>

            {/* Main content */}
            <div className="relative m-2 flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden rounded-2xl border border-border/70 bg-background md:ml-0">
                <header className="flex h-12 shrink-0 items-center justify-between gap-3 border-b border-border bg-background/95 px-4 backdrop-blur sm:px-6">
                    <div className="flex min-w-0 flex-1 items-center gap-2">
                        <button
                            type="button"
                            aria-label="Open navigation"
                            onClick={() => setNavOpen(true)}
                            className="-ml-2 flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground md:hidden"
                        >
                            <PanelLeft className="size-4" strokeWidth={1.7} />
                        </button>
                        <button
                            type="button"
                            aria-label={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
                            title={collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
                            onClick={toggleCollapsed}
                            className="-ml-2 hidden size-8 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground md:flex"
                        >
                            <CollapseIcon className="size-4" strokeWidth={1.7} />
                        </button>
                        {pageContext?.breadcrumbs?.length ? (
                            <nav
                                aria-label="Breadcrumb"
                                className="flex min-w-0 items-center gap-1.5 text-sm text-muted-foreground sm:gap-2"
                            >
                                {pageContext.breadcrumbs.map((crumb, i, all) => (
                                    <Fragment key={`${i}-${crumb.label}`}>
                                        {i > 0 && (
                                            <span aria-hidden="true" className="shrink-0">
                                                /
                                            </span>
                                        )}
                                        {crumb.href && i < all.length - 1 ? (
                                            <Link
                                                prefetch
                                                href={crumb.href}
                                                className="truncate transition-colors hover:text-foreground"
                                            >
                                                {crumb.label}
                                            </Link>
                                        ) : (
                                            <h1 className="flex min-w-0 items-center gap-1.5 font-medium text-foreground">
                                                {crumb.icon}
                                                <span className="truncate">{crumb.label}</span>
                                            </h1>
                                        )}
                                    </Fragment>
                                ))}
                            </nav>
                        ) : (
                            <h1 className="truncate text-sm font-medium text-foreground">{resolvedTitle}</h1>
                        )}
                    </div>
                    <div className="flex shrink-0 items-center justify-end gap-2">
                        {actions}
                        <div className="flex shrink-0 items-center gap-1">
                            {onlineCount !== undefined && (
                                <span
                                    title={`${onlineCount} ${onlineCount === 1 ? 'session' : 'sessions'} online`}
                                    className="mr-1 inline-flex shrink-0 items-center gap-1.5 text-xs text-muted-foreground tabular-nums"
                                >
                                    <span
                                        aria-hidden="true"
                                        className={`size-1.5 rounded-full ${onlineCount > 0 ? 'bg-emerald-500' : 'bg-muted-foreground/40'}`}
                                    />
                                    {onlineCount}
                                </span>
                            )}
                            <NotificationInbox />
                            <ModeToggle />
                            <PaletteMenu />
                            <DropdownMenu>
                                <DropdownMenuTrigger
                                    aria-label="Open user menu"
                                    className="ml-1 flex size-8 cursor-pointer items-center justify-center rounded-md transition-colors outline-none hover:bg-accent focus-visible:ring-2 focus-visible:ring-ring/40"
                                >
                                    <UserAvatar avatar={user?.avatar} />
                                </DropdownMenuTrigger>
                                <DropdownMenuContent align="end" className="w-56">
                                    <div className="px-2 py-1.5">
                                        <p className="truncate text-sm font-medium">{displayName}</p>
                                        <p className="truncate text-xs text-muted-foreground">{user?.email}</p>
                                    </div>
                                    <DropdownMenuSeparator />
                                    <DropdownMenuItem onClick={() => setAccountOpen(true)}>
                                        <User />
                                        Account settings
                                    </DropdownMenuItem>
                                    <DropdownMenuSeparator />
                                    {HELP_LINKS.map(({ label, href, icon: Icon }) => (
                                        <DropdownMenuItem
                                            key={label}
                                            render={<a href={href} target="_blank" rel="noopener noreferrer" />}
                                        >
                                            <Icon />
                                            {label}
                                        </DropdownMenuItem>
                                    ))}
                                    <DropdownMenuSeparator />
                                    <DropdownMenuItem onClick={logout}>
                                        <LogOut />
                                        Log out
                                    </DropdownMenuItem>
                                </DropdownMenuContent>
                            </DropdownMenu>
                        </div>
                    </div>
                </header>

                <main className="relative flex min-h-0 w-full min-w-0 flex-1 flex-col overflow-x-hidden overflow-y-auto overscroll-contain px-4 pt-4 sm:px-6 sm:pt-6 lg:px-8 lg:pt-8">
                    <div className="mx-auto flex min-h-0 w-full max-w-[1920px] min-w-0 flex-1 flex-col gap-6 after:-mt-6 after:block after:h-4 after:shrink-0 after:content-[''] sm:after:h-6 lg:after:h-8">
                        <DashboardRealtimeConnected.Provider value={realtimeConnected}>
                            {children}
                        </DashboardRealtimeConnected.Provider>
                    </div>
                </main>
            </div>

            <Sheet open={navOpen} onOpenChange={setNavOpen}>
                <SheetContent
                    side="left"
                    showCloseButton={false}
                    className="w-72 max-w-[85vw] bg-sidebar p-0 sm:data-[side=left]:max-w-72 md:hidden"
                >
                    <SheetTitle className="sr-only">Navigation</SheetTitle>
                    <SidebarPanel
                        currentPath={currentPath}
                        sidebarContext={sidebarContext}
                        onNavigate={() => setNavOpen(false)}
                        version={version}
                        onOpenUpdates={() => update.setOpen(true)}
                    />
                </SheetContent>
            </Sheet>

            {user && <AccountSheet user={user} open={accountOpen} onOpenChange={setAccountOpen} />}
            {version && <UpdateSheet version={version} update={update} />}

            <div
                onContextMenu={(event) => {
                    const toastElement = event.target instanceof Element && event.target.closest('[data-sonner-toast]');
                    if (event.button === 2 && toastElement) {
                        event.preventDefault();
                        dismissToast(toastElement);
                    }
                }}
                onPointerDownCapture={(event) => {
                    if (event.button === 2) event.stopPropagation();
                }}
                onPointerMoveCapture={(event) => {
                    // Keep Sonner's timer pause while preventing a mouse hold from becoming a swipe.
                    const primaryButtonHeld = (event.buttons & 1) !== 0;
                    if (event.pointerType === 'mouse' && primaryButtonHeld) event.stopPropagation();
                }}
            >
                <Toaster
                    position="bottom-right"
                    theme={dark ? 'dark' : 'light'}
                    closeButton
                    gap={8}
                    duration={5000}
                    icons={{
                        success: <CircleCheckIcon className="size-4 shrink-0" />,
                        info: <InfoIcon className="size-4 shrink-0" />,
                        warning: <TriangleAlertIcon className="size-4 shrink-0" />,
                        error: <OctagonXIcon className="size-4 shrink-0" />,
                        loading: <Loader2Icon className="size-4 shrink-0 animate-spin" />,
                    }}
                    toastOptions={{
                        classNames: {
                            toast: 'app-toast',
                            title: 'app-toast-title',
                            description: 'app-toast-description',
                            actionButton: 'app-toast-action',
                            cancelButton: 'app-toast-cancel',
                            closeButton: 'app-toast-close',
                        },
                    }}
                />
            </div>
        </div>
    );
}
