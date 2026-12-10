import { router } from '@inertiajs/react';
import { Ban } from 'lucide-react';
import { useState } from 'react';
import { Button } from '../ui/button';

export function CancelDeploymentButton({ id }: { id: number }) {
    const [cancelling, setCancelling] = useState(false);

    return (
        <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={cancelling}
            onClick={() => {
                setCancelling(true);
                router.post(
                    `/deployments/${id}/cancel`,
                    {},
                    { preserveScroll: true, preserveState: true, onFinish: () => setCancelling(false) },
                );
            }}
        >
            <Ban className="size-3.5" />
            {cancelling ? 'Cancelling...' : 'Cancel'}
        </Button>
    );
}
