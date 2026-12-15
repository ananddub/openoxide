import { router } from '@inertiajs/react';
import { Ban } from 'lucide-react';
import { type ReactNode, useState } from 'react';
import { cn } from '../../lib/utils';

/**
 * The active status control itself ("Deploying...", "Running", "Active Build"):
 * hover or focus swaps its content for "Cancel"; clicking cancels the deployment.
 */
export function CancelDeploymentButton({
    id,
    children,
    className,
}: {
    id: number | null | undefined;
    children: ReactNode;
    className?: string;
}) {
    const [cancelling, setCancelling] = useState(false);

    if (!id) return <span className={className}>{children}</span>;

    return (
        <button
            type="button"
            disabled={cancelling}
            title="Click to cancel deployment"
            aria-label={cancelling ? 'Cancelling deployment' : 'Deploying, click to cancel'}
            onClick={(event) => {
                event.stopPropagation();
                setCancelling(true);
                router.post(
                    `/deployments/${id}/cancel`,
                    {},
                    {
                        preserveScroll: true,
                        preserveState: true,
                        onFinish: () => setCancelling(false),
                    },
                );
            }}
            className={cn(
                'group/cancel relative inline-flex cursor-pointer items-center justify-center rounded-md transition-colors hover:bg-destructive/10 hover:text-destructive focus-visible:bg-destructive/10 focus-visible:text-destructive focus-visible:outline-2 focus-visible:outline-ring disabled:cursor-default disabled:opacity-70',
                className,
            )}
        >
            <span className="inline-flex items-center gap-1.5 group-hover/cancel:invisible group-focus-visible/cancel:invisible">
                {cancelling ? 'Cancelling...' : children}
            </span>
            {!cancelling && (
                <span className="absolute inset-0 hidden items-center justify-center gap-1.5 font-medium group-hover/cancel:flex group-focus-visible/cancel:flex">
                    <Ban className="size-3.5" />
                    Cancel
                </span>
            )}
        </button>
    );
}
