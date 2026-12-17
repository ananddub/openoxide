import { useEffect, useState } from 'react';

export interface ServiceSecrets {
    env_vars: string;
    db_password: string;
}

/** Secrets are never part of the page props; each read goes to the authenticated endpoint. */
export async function fetchServiceSecrets(serviceId: number): Promise<ServiceSecrets> {
    const response = await fetch(`/services/${serviceId}/secrets`, {
        headers: { Accept: 'application/json', 'X-Requested-With': 'XMLHttpRequest' },
        credentials: 'same-origin',
        cache: 'no-store',
    });
    if (!response.ok) throw new Error('Could not load secrets');
    return response.json();
}

/** Refetches each time it becomes `enabled`; `secrets` stays null until the first response arrives. */
export function useServiceSecrets(serviceId: number, enabled: boolean) {
    const [secrets, setSecrets] = useState<ServiceSecrets | null>(null);
    const [failed, setFailed] = useState(false);

    useEffect(() => {
        if (!enabled) return;
        let cancelled = false;
        setFailed(false);
        fetchServiceSecrets(serviceId)
            .then((loaded) => !cancelled && setSecrets(loaded))
            .catch(() => !cancelled && setFailed(true));
        return () => {
            cancelled = true;
        };
    }, [serviceId, enabled]);

    return { secrets, failed, loading: enabled && !secrets && !failed };
}

/** Environment env vars follow the same rule: fetched on demand, never in page props. */
export function useEnvironmentSecrets(environmentId: number, enabled: boolean) {
    const [envVars, setEnvVars] = useState<string | null>(null);
    const [failed, setFailed] = useState(false);

    useEffect(() => {
        if (!enabled) {
            setEnvVars(null);
            return;
        }
        let cancelled = false;
        setFailed(false);
        fetch(`/environments/${environmentId}/variables`, {
            headers: { Accept: 'application/json', 'X-Requested-With': 'XMLHttpRequest' },
            credentials: 'same-origin',
            cache: 'no-store',
        })
            .then((response) => {
                if (!response.ok) throw new Error('Could not load environment variables');
                return response.json();
            })
            .then((loaded: { env_vars: string }) => !cancelled && setEnvVars(loaded.env_vars))
            .catch(() => !cancelled && setFailed(true));
        return () => {
            cancelled = true;
        };
    }, [environmentId, enabled]);

    return { envVars, failed, loading: enabled && envVars === null && !failed };
}
