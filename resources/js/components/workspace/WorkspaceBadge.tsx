import { useEffect, useState } from 'react';
import { cn } from '../../lib/utils';
import { ROLE_LABEL, type WorkspaceRole } from '../../types/workspace';

/** The workspace's photo, or a letter tile tinted by its id so neighbouring workspaces look different. */
export function WorkspaceBadge({
    name,
    id,
    photoUrl,
    className,
}: {
    name: string;
    id: number;
    photoUrl?: string | null;
    className?: string;
}) {
    const [failed, setFailed] = useState(false);
    useEffect(() => setFailed(false), [photoUrl]);

    const base = 'flex size-6 shrink-0 items-center justify-center overflow-hidden rounded-md';
    if (photoUrl && !failed) {
        return (
            <img
                src={photoUrl}
                alt=""
                onError={() => setFailed(true)}
                className={cn(base, 'object-contain', className)}
            />
        );
    }

    const hue = (id * 67) % 360;
    return (
        <span
            aria-hidden="true"
            className={cn(base, 'text-[11px] font-semibold text-white', className)}
            style={{ backgroundColor: `hsl(${hue} 55% 45%)` }}
        >
            {name.trim().charAt(0).toUpperCase() || 'W'}
        </span>
    );
}

const ROLE_STYLE: Record<WorkspaceRole, string> = {
    owner: 'bg-primary/10 text-primary',
    admin: 'bg-sky-500/10 text-sky-700 dark:text-sky-400',
    member: 'bg-foreground/[0.06] text-muted-foreground',
};

export function WorkspaceRoleBadge({ role, className }: { role: WorkspaceRole; className?: string }) {
    return (
        <span
            className={cn(
                'inline-flex h-5 items-center rounded-full px-2 text-[11px] leading-none font-medium',
                ROLE_STYLE[role],
                className,
            )}
        >
            {ROLE_LABEL[role]}
        </span>
    );
}
