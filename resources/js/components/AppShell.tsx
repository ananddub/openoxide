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
    KeyRound,
    Loader2Icon,
    PanelLeft,
    LogOut,
    MessageSquare,
    OctagonXIcon,
    Package,
    Rocket,
    Search,
    Server,
    Tags,
    TriangleAlertIcon,
    User,
} from 'lucide-react';
import { type ComponentType, Fragment, type ReactNode, useEffect, useRef, useState } from 'react';
import { Toaster } from 'sonner';
import { useDashboardPresence } from '../hooks/useDashboardPresence';
import { DashboardRealtimeConnected, useDashboardRealtime } from '../hooks/useDashboardRealtime';
import { type SidebarContext, usePageContext } from '../lib/pageContextNav';
import { dismissToast, toast } from '../lib/toast';
import { Logo } from './Logo';
import { NotificationInbox } from './NotificationInbox';
import { ModeToggle, PaletteMenu, useDarkMode } from './ThemeMenu';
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
    auth?: {
        user?: AccountUser | null;
    };
}

interface NavItem {
    label: string;
    href: string;
    icon: ComponentType<{ className?: string; strokeWidth?: number }>;
    disabled?: boolean;
}

const SECTIONS: NavItem[][] = [
    [
        { label: 'Projects', href: '/projects', icon: Folder },
        { label: 'Deployments', href: '/deployments', icon: Rocket },
        { label: 'Schedules', href: '/schedules', icon: Clock },
    ],
    [
        { label: 'Remote Servers', href: '/servers', icon: Server },
        { label: 'Web Server', href: '/infra', icon: Activity },
    ],
    [
        { label: 'SSH Keys', href: '/ssh-keys', icon: KeyRound },
        { label: 'Git Providers', href: '/git-providers', icon: GitBranch },
        { label: 'Certificates', href: '/certificates', icon: FileKey },
        { label: 'AI Providers', href: '/ai', icon: Bot, disabled: true },
        { label: 'Tags', href: '/tags', icon: Tags },
        { label: 'Registry', href: '/registries', icon: Package },
        { label: 'Vault Providers', href: '/vault-providers', icon: KeyRound },
        { label: 'DNS Providers', href: '/dns-providers', icon: Globe },
        { label: 'S3 Destinations', href: '/destinations', icon: Database },
        { label: 'Notifications', href: '/notification-channels', icon: Bell },
    ],
    [{ label: 'Audit Log', href: '/audit-logs', icon: ClipboardList }],
];

const REPOSITORY = 'https://github.com/ananddub/openoxide';

const HELP_LINKS = [
    { label: 'Documentation', href: `${REPOSITORY}#readme`, icon: BookOpen },
    { label: 'Support', href: `${REPOSITORY}/issues`, icon: CircleHelp },
    { label: 'Feedback', href: `${REPOSITORY}/issues/new`, icon: MessageSquare },
];

function SidebarPanel({
    currentPath,
    sidebarContext,
    onNavigate,
}: {
    currentPath: string;
    sidebarContext: SidebarContext | null;
    onNavigate?: () => void;
}) {
    return (
        <>
            <div className="flex h-12 shrink-0 items-center border-b border-sidebar-border gap-2.5 px-3">
                <Link prefetch href="/projects" onClick={onNavigate} className="flex min-w-0 items-center gap-2.5">
                    <Logo className="size-5 shrink-0 text-foreground" />
                    <span className="truncate text-sm font-semibold tracking-tight text-sidebar-foreground">
                        OpenOxide
                    </span>
                </Link>
            </div>

            {/* Nav body */}
            <div className="relative min-h-0 flex-1 overflow-hidden">
                <nav className="h-full overflow-y-auto pt-4 pb-6">
                    {/* Search trigger row */}
                    <div className="px-2 py-1">
                        <button
                            type="button"
                            className="flex h-8 w-full items-center rounded-lg border border-foreground/15 bg-muted text-[13px] text-muted-foreground transition-colors hover:text-foreground gap-2.5 px-2.5"
                        >
                            <Search className="size-4 shrink-0" strokeWidth={1.7} />
                            <span className="flex-1 text-left">Search</span>
                            <kbd className="rounded border border-border/60 bg-sidebar-accent/50 px-1.5 py-0.5 text-[10px] font-normal text-muted-foreground">
                                ⌘K
                            </kbd>
                        </button>
                    </div>

                    {sidebarContext && (
                        <div className="animate-in duration-200 fade-in-0">
                            <div className="space-y-1 px-2 py-1">
                                <Link
                                    prefetch
                                    href={sidebarContext.backHref}
                                    onClick={onNavigate}
                                    aria-label={`Back — ${sidebarContext.label}`}
                                    className="relative flex h-9 w-full items-center rounded-md text-[13px] font-medium text-foreground transition-colors outline-none hover:bg-sidebar-accent focus-visible:ring-2 focus-visible:ring-ring/40"
                                >
                                    <span className="grid size-9 shrink-0 place-content-center">
                                        <ChevronLeft className="size-4 text-muted-foreground" strokeWidth={2} />
                                    </span>
                                    <span className="min-w-0 flex-1 truncate pr-9 text-center text-sm font-semibold">
                                        {sidebarContext.label}
                                    </span>
                                </Link>
                                {sidebarContext.items.map((item) => {
                                    const Icon = item.icon;
                                    const active = item.id === sidebarContext.active;
                                    return (
                                        <button
                                            key={item.id}
                                            type="button"
                                            onClick={() => {
                                                sidebarContext.onSelect(item.id);
                                                onNavigate?.();
                                            }}
                                            className={`relative flex h-9 w-full cursor-pointer items-center rounded-md text-[13px] font-medium transition-colors outline-none hover:bg-sidebar-accent hover:text-foreground ${
                                                active
                                                    ? 'bg-sidebar-accent text-foreground [&_svg]:text-sidebar-primary'
                                                    : 'text-muted-foreground'
                                            }`}
                                        >
                                            <span className="grid size-9 shrink-0 place-content-center">
                                                <Icon className="size-4" strokeWidth={1.7} />
                                            </span>
                                            <span className="min-w-0 flex-1 truncate text-left">{item.label}</span>
                                        </button>
                                    );
                                })}
                            </div>
                        </div>
                    )}

                    {!sidebarContext &&
                        SECTIONS.map((items, idx) => (
                            <div key={idx}>
                                <div className="my-1.5 h-px bg-sidebar-border" />
                                <div className="space-y-0.5 px-2 py-0.5">
                                    {items.map((item) => {
                                        const Icon = item.icon;
                                        if (item.disabled) {
                                            return (
                                                <div
                                                    key={item.href}
                                                    aria-disabled="true"
                                                    title="Coming soon"
                                                    className="flex h-8 cursor-not-allowed items-center rounded-md text-[13px] font-medium text-muted-foreground opacity-45 select-none gap-2.5 px-2.5"
                                                >
                                                    <Icon className="size-4 shrink-0" strokeWidth={1.7} />
                                                    <span className="flex-1 truncate">{item.label}</span>
                                                    <span className="rounded bg-foreground/[0.06] px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground">
                                                        Soon
                                                    </span>
                                                </div>
                                            );
                                        }
                                        const active =
                                            currentPath === item.href || currentPath.startsWith(`${item.href}/`);
                                        return (
                                            <Link
                                                prefetch
                                                key={item.href}
                                                href={item.href}
                                                onClick={onNavigate}
                                                className={`flex h-8 items-center rounded-md text-[13px] font-medium transition-colors gap-2.5 px-2.5 ${
                                                    active
                                                        ? 'bg-sidebar-accent text-foreground [&_svg]:text-sidebar-primary'
                                                        : 'text-muted-foreground hover:bg-secondary hover:text-foreground'
                                                }`}
                                            >
                                                <Icon className="size-4 shrink-0" strokeWidth={1.7} />
                                                <span className="flex-1 truncate">{item.label}</span>
                                            </Link>
                                        );
                                    })}
                                </div>
                            </div>
                        ))}

                    {!sidebarContext && (
                        <div>
                            <div className="my-1.5 h-px bg-sidebar-border" />
                            <div className="space-y-0.5 px-2 py-0.5">
                                {HELP_LINKS.map(({ label, href, icon: Icon }) => (
                                    <a
                                        key={label}
                                        href={href}
                                        target="_blank"
                                        rel="noopener noreferrer"
                                        className="flex h-8 items-center rounded-md text-[13px] font-medium text-muted-foreground transition-colors gap-2.5 px-2.5 hover:bg-secondary hover:text-foreground"
                                    >
                                        <Icon className="size-4 shrink-0" strokeWidth={1.7} />
                                        <span className="flex-1 truncate">{label}</span>
                                    </a>
                                ))}
                            </div>
                        </div>
                    )}
                </nav>
                <div className="pointer-events-none absolute inset-x-0 bottom-0 h-6 bg-gradient-to-t from-sidebar to-transparent" />
            </div>
        </>
    );
}

export function AppShell({ title, actions, children }: { title?: string; actions?: ReactNode; children: ReactNode }) {
    const { url, props } = usePage<SharedProps>();
    const currentPath = url.split('?')[0];
    const resolvedTitle =
        title ??
        SECTIONS.flat().find((n) => currentPath === n.href || currentPath.startsWith(`${n.href}/`))?.label ??
        (currentPath === '/account' || currentPath === '/settings' ? 'Account' : 'OpenOxide');
    const user = props.auth?.user;
    const realtimeConnected = useDashboardRealtime(user?.id);
    const onlineCount = useDashboardPresence(user?.id);
    const dark = useDarkMode();
    const pageContext = usePageContext();
    const sidebarContext: SidebarContext | null = pageContext && 'items' in pageContext ? pageContext : null;
    const [accountOpen, setAccountOpen] = useState(false);
    const [navOpen, setNavOpen] = useState(false);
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

    const logout = () => {
        router.post('/logout');
    };

    const displayName = user?.name || user?.email?.split('@')[0] || 'User';

    return (
        <div className="relative flex h-dvh overflow-clip bg-background text-foreground">
            <aside className="relative hidden min-h-0 w-60 shrink-0 flex-col border-r border-sidebar-border bg-sidebar md:flex">
                {/* Top workspace band: h-12 + border-b matching topbar */}
                <SidebarPanel currentPath={currentPath} sidebarContext={sidebarContext} />
            </aside>

            {/* Main content */}
            <div className="relative flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
                <header className="grid h-12 shrink-0 grid-cols-[1fr_auto_1fr] items-center border-b border-border bg-card/60 px-6 backdrop-blur">
                    <div className="col-start-1 flex min-w-0 items-center gap-2">
                        <button
                            type="button"
                            aria-label="Open navigation"
                            onClick={() => setNavOpen(true)}
                            className="-ml-2 flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground md:hidden"
                        >
                            <PanelLeft className="size-4" strokeWidth={1.7} />
                        </button>
                        {!pageContext?.breadcrumbs?.length && (
                            <h1 className="truncate text-sm font-medium text-foreground">{resolvedTitle}</h1>
                        )}
                    </div>
                    {pageContext?.breadcrumbs?.length ? (
                        <nav
                            aria-label="Breadcrumb"
                            className="col-start-2 flex min-w-0 items-center justify-center gap-2 text-sm text-muted-foreground"
                        >
                            {pageContext.breadcrumbs.map((crumb, i, all) => (
                                <Fragment key={`${i}-${crumb.label}`}>
                                    {i > 0 && <span>/</span>}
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
                    ) : null}
                    <div className="col-start-3 flex items-center justify-end gap-2">
                        {actions}
                        <div className="flex shrink-0 items-center gap-1">
                            {onlineCount !== undefined && (
                                <>
                                    <span
                                        title={`${onlineCount} ${onlineCount === 1 ? 'session' : 'sessions'} online`}
                                        className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap text-xs text-muted-foreground tabular-nums"
                                    >
                                        <span
                                            aria-hidden="true"
                                            className={`size-1.5 rounded-full ${onlineCount > 0 ? 'bg-emerald-500' : 'bg-muted-foreground/40'}`}
                                        />
                                        {onlineCount} online
                                    </span>
                                    <span aria-hidden="true" className="mx-2 h-4 w-px bg-border" />
                                </>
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
                                    <DropdownMenuItem onClick={logout}>
                                        <LogOut />
                                        Log out
                                    </DropdownMenuItem>
                                </DropdownMenuContent>
                            </DropdownMenu>
                        </div>
                    </div>
                </header>

                <main className="relative mx-auto flex min-h-0 w-full min-w-0 max-w-[1920px] flex-1 flex-col gap-6 overflow-x-hidden overflow-y-auto overscroll-contain px-4 pt-4 pb-6">
                    <DashboardRealtimeConnected.Provider value={realtimeConnected}>
                        {children}
                    </DashboardRealtimeConnected.Provider>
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
                    />
                </SheetContent>
            </Sheet>

            {user && <AccountSheet user={user} open={accountOpen} onOpenChange={setAccountOpen} />}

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
                    richColors
                    icons={{
                        success: <CircleCheckIcon className="size-4 shrink-0 text-emerald-600 dark:text-emerald-400" />,
                        info: <InfoIcon className="size-4 shrink-0 text-sky-600 dark:text-sky-400" />,
                        warning: <TriangleAlertIcon className="size-4 shrink-0 text-amber-600 dark:text-amber-400" />,
                        error: <OctagonXIcon className="size-4 shrink-0 text-rose-600 dark:text-rose-400" />,
                        loading: <Loader2Icon className="size-4 shrink-0 animate-spin text-primary" />,
                    }}
                    toastOptions={{
                        style: {
                            borderRadius: '10px',
                            fontSize: '12px',
                            fontWeight: '600',
                            padding: '12px 14px',
                        },
                    }}
                />
            </div>
        </div>
    );
}
