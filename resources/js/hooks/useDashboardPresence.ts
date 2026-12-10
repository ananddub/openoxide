import { echo, echoIsConfigured } from '@laravel/echo-react';
import { useEffect, useState } from 'react';

interface Member {
    session_id: string;
}

export function useDashboardPresence(userId: number | undefined) {
    const [onlineCount, setOnlineCount] = useState<number>();

    useEffect(() => {
        if (userId == null || !echoIsConfigured()) return;

        const client = echo<'reverb'>();
        let members: Set<string> | undefined;

        function reset() {
            members = undefined;
            setOnlineCount(undefined);
        }

        const unsubscribe = client.connector.onConnectionChange((status) => {
            if (status !== 'connected') reset();
        });

        client
            .join('dashboard')
            .here((present: Member[]) => {
                members = new Set(present.map(({ session_id }) => session_id));
                setOnlineCount(members.size);
            })
            .joining(({ session_id }: Member) => {
                if (!members) return;
                members.add(session_id);
                setOnlineCount(members.size);
            })
            .leaving(({ session_id }: Member) => {
                if (!members) return;
                members.delete(session_id);
                setOnlineCount(members.size);
            })
            .error(reset);

        return () => {
            unsubscribe();
            client.leaveChannel('presence-dashboard');
            reset();
        };
    }, [userId]);

    return onlineCount;
}
