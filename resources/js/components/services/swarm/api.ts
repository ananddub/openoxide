import { csrfToken } from '../../../lib/csrfToken';
import type { SwarmSettings } from './types';

export type ApiResult<T> =
    | { ok: true; data: T }
    | {
          ok: false;
          status: number;
          message: string;
          errors: Record<string, string>;
      };

export interface SwarmSettingsView {
    deploy_mode: 'standalone' | 'swarm';
    settings: SwarmSettings;
    replicas: number;
    registry_id: number | null;
    last_update_state: string | null;
    image_digest: string | null;
    notices: string[];
}

export interface SwarmTask {
    id: string;
    name: string;
    image: string;
    node: string;
    desired_state: string;
    current_state: string;
    error: string;
    /** The panel server registered for the node; a shell needs one. */
    server_id: number | null;
}

/** First message per field of an `errors: { field: [message] }` body. */
function flatten(errors: unknown): Record<string, string> {
    const out: Record<string, string> = {};
    if (errors && typeof errors === 'object') {
        for (const [field, messages] of Object.entries(errors as Record<string, unknown>)) {
            out[field] = Array.isArray(messages) ? String(messages[0] ?? '') : String(messages);
        }
    }
    return out;
}

export async function swarmRequest<T>(method: string, url: string, body?: unknown): Promise<ApiResult<T>> {
    try {
        const response = await fetch(url, {
            method,
            headers: {
                Accept: 'application/json',
                ...(body === undefined ? {} : { 'Content-Type': 'application/json' }),
                'X-XSRF-TOKEN': csrfToken(),
            },
            body: body === undefined ? undefined : JSON.stringify(body),
        });
        const data: unknown = await response.json().catch(() => ({}));
        if (response.ok) return { ok: true, data: data as T };
        const failure = data as { message?: string; errors?: unknown };
        return {
            ok: false,
            status: response.status,
            message: failure.message ?? `Request failed (${response.status}).`,
            errors: flatten(failure.errors),
        };
    } catch {
        return {
            ok: false,
            status: 0,
            message: 'The panel could not be reached.',
            errors: {},
        };
    }
}

export const loadSwarm = (serviceId: number) => swarmRequest<SwarmSettingsView>('GET', `/services/${serviceId}/swarm`);

export const saveSwarm = (serviceId: number, settings: SwarmSettings) =>
    swarmRequest<SwarmSettingsView>('PUT', `/services/${serviceId}/swarm`, {
        settings,
    });

export const loadSwarmTasks = (serviceId: number) =>
    swarmRequest<SwarmTask[]>('GET', `/services/${serviceId}/swarm/tasks`);

export const scaleService = (serviceId: number, replicas: number) =>
    swarmRequest<{ replicas: number; converged: boolean }>('POST', `/services/${serviceId}/scalings`, { replicas });

export const rollbackSwarm = (serviceId: number) =>
    swarmRequest<{ state: string; converged: boolean }>('POST', `/services/${serviceId}/swarm/rollbacks`, {});

/** The slot of `openoxide-svc-3_app.2` style task names, for replica pickers. */
export function taskSlot(task: Pick<SwarmTask, 'name'>): string {
    return task.name.split('.')[1] ?? task.name;
}
