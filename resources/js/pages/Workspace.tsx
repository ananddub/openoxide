import { Head, usePage } from '@inertiajs/react';
import { SectionHeader } from '../components/ListKit';
import { WorkspaceBadge, WorkspaceRoleBadge } from '../components/workspace/WorkspaceBadge';
import { WorkspaceSettingsPanel } from '../components/workspace/WorkspaceSettings';
import type { SharedWorkspaces, WorkspaceSettingsData } from '../types/workspace';

/** The settings sheet's content as a page, for a direct visit or a link to /workspace. */
export default function Workspace({ workspaceSettings }: { workspaceSettings: WorkspaceSettingsData }) {
    const { active } = usePage<{ auth: { workspaces: SharedWorkspaces } }>().props.auth.workspaces;

    return (
        <>
            <Head title="Workspace" />
            <SectionHeader
                title={
                    <span className="flex items-center gap-3">
                        <WorkspaceBadge
                            name={active.name}
                            id={active.id}
                            photoUrl={active.photo_url}
                            className="size-9 text-sm"
                        />
                        {active.name}
                        <WorkspaceRoleBadge role={active.role} />
                    </span>
                }
                description="Workspace settings, members and access."
            />
            <div className="max-w-3xl rounded-xl border border-border bg-card px-8 py-7">
                <WorkspaceSettingsPanel settings={workspaceSettings} />
            </div>
        </>
    );
}
