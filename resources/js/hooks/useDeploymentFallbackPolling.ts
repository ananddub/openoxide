import { usePoll } from '@inertiajs/react';
import { useContext, useEffect } from 'react';
import { DashboardRealtimeConnected } from './useDashboardRealtime';

export function useDeploymentFallbackPolling(active: boolean, only: string[]) {
    const connected = useContext(DashboardRealtimeConnected);
    const { start, stop } = usePoll(2000, { only }, { autoStart: false });

    useEffect(() => {
        if (active && !connected) start();
        return stop;
    }, [active, connected, start, stop]);

    return connected;
}
