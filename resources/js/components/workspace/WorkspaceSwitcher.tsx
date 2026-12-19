import { router, usePage } from '@inertiajs/react';
import { Check, ChevronsUpDown, Pencil, Plus, Star } from 'lucide-react';
import { useState } from 'react';
import type { SharedWorkspaces } from '../../types/workspace';
import { ROLE_LABEL } from '../../types/workspace';
import {
    DropdownMenu,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuSeparator,
    DropdownMenuTrigger,
} from '../ui/dropdown';
import { CreateWorkspaceSheet } from './CreateWorkspaceSheet';
import { WorkspaceBadge } from './WorkspaceBadge';
import { WorkspaceSettingsSheet } from './WorkspaceSettings';

/** The sidebar's workspace picker. Switching reloads the page with the other workspace's data. */
export function WorkspaceSwitcher({ collapsed = false, onNavigate }: { collapsed?: boolean; onNavigate?: () => void }) {
    const workspaces = usePage<{ auth?: { workspaces?: SharedWorkspaces } }>().props.auth?.workspaces;
    const [open, setOpen] = useState(false);
    const [creating, setCreating] = useState(false);
    const [configuring, setConfiguring] = useState(false);
    if (!workspaces) return null;
    const { active, all } = workspaces;

    const switchTo = (id: number, then?: () => void) => {
        setOpen(false);
        if (id === active.id) return then?.();
        onNavigate?.();
        router.put('/active-workspace', { workspace_id: id }, { onSuccess: then });
    };

    const toggleStar = (id: number, starred: boolean) =>
        router.put(`/workspaces/${id}/star`, { starred }, { preserveScroll: true, preserveState: true });

    return (
        <>
            <DropdownMenu open={open} onOpenChange={setOpen}>
                <DropdownMenuTrigger
                    aria-label={`Workspace: ${active.name}`}
                    title={collapsed ? active.name : undefined}
                    className={`flex h-10 w-full cursor-pointer items-center rounded-lg text-left outline-none transition-colors hover:bg-sidebar-accent/50 focus-visible:ring-2 focus-visible:ring-ring/40 data-popup-open:bg-sidebar-accent/50 ${collapsed ? 'justify-center px-0' : 'gap-2.5 px-2'}`}
                >
                    <WorkspaceBadge
                        name={active.name}
                        id={active.id}
                        photoUrl={active.photo_url}
                        className="size-7 rounded-lg text-xs"
                    />
                    {!collapsed && (
                        <>
                            <span className="min-w-0 flex-1">
                                <span className="block truncate text-[13px] leading-tight font-medium">
                                    {active.name}
                                </span>
                                <span className="block text-[11px] leading-tight text-muted-foreground">
                                    {ROLE_LABEL[active.role]}
                                </span>
                            </span>
                            <ChevronsUpDown className="size-3.5 shrink-0 text-muted-foreground" />
                        </>
                    )}
                </DropdownMenuTrigger>
                <DropdownMenuContent align="start" className="w-72 p-0">
                    <div className="flex max-h-72 flex-col gap-0.5 overflow-y-auto p-1.5">
                        {all.map((workspace) => {
                            const isActive = workspace.id === active.id;
                            return (
                                <div key={workspace.id} className="group/row relative">
                                    <DropdownMenuItem
                                        onClick={() => switchTo(workspace.id)}
                                        className={`gap-2.5 py-1.5 pr-16 ${isActive ? 'bg-accent/50' : ''}`}
                                    >
                                        <WorkspaceBadge
                                            name={workspace.name}
                                            id={workspace.id}
                                            photoUrl={workspace.photo_url}
                                            className="size-6 rounded-md text-[11px]"
                                        />
                                        <span className="min-w-0 flex-1 truncate text-[13px] font-medium">
                                            {workspace.name}
                                        </span>
                                    </DropdownMenuItem>
                                    <span className="pointer-events-none absolute inset-y-0 right-2.5 flex items-center gap-1.5 text-muted-foreground transition-opacity group-focus-within/row:opacity-0 group-hover/row:opacity-0">
                                        {workspace.starred && (
                                            <Star className="size-3.5 fill-amber-500 text-amber-500" />
                                        )}
                                        {isActive && <Check className="size-4 text-foreground" />}
                                    </span>
                                    <div className="absolute inset-y-0 right-1.5 flex items-center gap-0.5 opacity-0 transition-opacity group-focus-within/row:opacity-100 group-hover/row:opacity-100">
                                        <button
                                            type="button"
                                            aria-label={`${workspace.starred ? 'Unstar' : 'Star'} ${workspace.name}`}
                                            aria-pressed={workspace.starred}
                                            title={workspace.starred ? 'Unstar' : 'Pin to top'}
                                            onClick={() => toggleStar(workspace.id, !workspace.starred)}
                                            className={`flex size-6 cursor-pointer items-center justify-center rounded-md outline-none transition-colors hover:bg-background focus-visible:ring-2 focus-visible:ring-ring/40 ${workspace.starred ? 'text-amber-500' : 'text-muted-foreground hover:text-foreground'}`}
                                        >
                                            <Star className={`size-3.5 ${workspace.starred ? 'fill-current' : ''}`} />
                                        </button>
                                        <button
                                            type="button"
                                            aria-label={`Edit ${workspace.name}`}
                                            title="Edit workspace"
                                            onClick={() => switchTo(workspace.id, () => setConfiguring(true))}
                                            className="flex size-6 cursor-pointer items-center justify-center rounded-md text-muted-foreground outline-none transition-colors hover:bg-background hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40"
                                        >
                                            <Pencil className="size-3.5" />
                                        </button>
                                    </div>
                                </div>
                            );
                        })}
                    </div>
                    <DropdownMenuSeparator className="m-0" />
                    <div className="p-1.5">
                        <DropdownMenuItem
                            onClick={() => setCreating(true)}
                            className="gap-2.5 py-1.5 text-[13px] text-muted-foreground"
                        >
                            <span className="flex size-6 items-center justify-center rounded-md border border-dashed border-border">
                                <Plus className="size-3.5" />
                            </span>
                            New workspace
                        </DropdownMenuItem>
                    </div>
                </DropdownMenuContent>
            </DropdownMenu>
            <CreateWorkspaceSheet open={creating} onOpenChange={setCreating} />
            <WorkspaceSettingsSheet open={configuring} onOpenChange={setConfiguring} />
        </>
    );
}
