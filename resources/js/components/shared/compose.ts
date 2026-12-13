import { load as yamlLoad } from 'js-yaml';

export interface ParsedComposeNode {
    name: string;
    image?: string;
    dependsOn: string[];
    envCount: number;
    volumes: string[];
    ports: string[];
    /** Ports the container listens on, from `ports` and `expose`. */
    containerPorts: number[];
}

/** `127.0.0.1:${WEB_PORT:-8080}:80/tcp` → `80`. Ranges and unset variables yield nothing. */
function containerPort(entry: unknown): number | null {
    const raw = typeof entry === 'object' && entry ? (entry as { target?: unknown }).target : entry;
    if (typeof raw !== 'string' && typeof raw !== 'number') return null;
    const target = String(raw)
        .replace(/\$\{[^}:-]+:?-([^}]*)\}/g, '$1')
        .split(':')
        .pop()!
        .split('/')[0];
    const port = Number(target);
    return Number.isInteger(port) && port > 0 && port <= 65535 ? port : null;
}

type ComposeEntries = [string, Record<string, unknown> | null][];

function composeDocument(yaml: string | null | undefined): { services: ComposeEntries; volumes: ComposeEntries } {
    let doc: { services?: unknown; volumes?: unknown } | null | undefined;
    try {
        doc = yamlLoad(
            (yaml ?? '')
                .trim()
                .replace(/^```[a-zA-Z]*\n?/, '')
                .replace(/\n?```$/, ''),
        ) as typeof doc;
    } catch {
        // An unreadable file declares nothing.
    }
    const entries = (map: unknown): ComposeEntries =>
        map && typeof map === 'object' && !Array.isArray(map) ? (Object.entries(map) as ComposeEntries) : [];
    return { services: entries(doc?.services), volumes: entries(doc?.volumes) };
}

export interface ComposeVolume {
    /** The name Docker knows the volume by on the server. */
    name: string;
    /** The name the compose file uses. */
    key: string;
    /** The first service mounting it, and where. */
    service: string | null;
    target: string | null;
}

/** Named volumes of a stack. `project` is the `docker compose -p` name Docker prefixes them with. */
export function composeVolumes(yaml: string | null | undefined, project: number | string): ComposeVolume[] {
    const { services, volumes } = composeDocument(yaml);
    const mounts = services.flatMap(([service, raw]) =>
        (Array.isArray(raw?.volumes) ? raw.volumes : []).map((v: unknown) => {
            if (typeof v === 'string') {
                const [source, target] = v.split(':');
                return { service, source, target };
            }
            const { source, target } = (v ?? {}) as { source?: string; target?: string };
            return { service, source, target };
        }),
    );

    return volumes.map(([key, raw]) => {
        const declared = typeof raw?.name === 'string' ? raw.name.replace(/\$\{[^}:-]+:?-([^}]*)\}/g, '$1') : null;
        const mount = mounts.find((m) => m.source === key);
        return {
            name: declared ?? (raw?.external ? key : `${project}_${key}`),
            key,
            service: mount?.service ?? null,
            target: mount?.target ?? null,
        };
    });
}

export function parseComposeServiceNames(yaml: string | null | undefined): ParsedComposeNode[] {
    return composeDocument(yaml).services.map(([name, raw]) => {
        const s = raw ?? {};
        const dep = s.depends_on;
        const env = s.environment;
        const build = s.build as string | { context?: string } | undefined;
        const declared = [s.ports, s.expose].flatMap((list) => (Array.isArray(list) ? list : []));
        return {
            containerPorts: [...new Set(declared.map(containerPort).filter((port) => port !== null))],
            name,
            image:
                (s.image as string | undefined) ??
                (build ? `build: ${typeof build === 'string' ? build : (build.context ?? '.')}` : undefined),
            dependsOn: Array.isArray(dep) ? dep.map(String) : dep && typeof dep === 'object' ? Object.keys(dep) : [],
            envCount: Array.isArray(env) ? env.length : env && typeof env === 'object' ? Object.keys(env).length : 0,
            volumes: (Array.isArray(s.volumes) ? s.volumes : []).map((v) => {
                const str = typeof v === 'string' ? v : String((v as { source?: string }).source ?? v);
                const parts = str.split(':');
                return parts.length > 1 ? parts[1] : parts[0];
            }),
            ports: (Array.isArray(s.ports) ? s.ports : []).map((p) =>
                typeof p === 'object' && p ? String((p as { target?: unknown }).target) : String(p),
            ),
        };
    });
}

/** The pasted compose file, unless the stack deploys one from a repository instead. */
export function pastedCompose(service: {
    compose_yaml: string | null;
    repo_url?: string | null;
    source_type?: string | null;
}): string | null {
    return service.repo_url?.trim() && service.source_type !== 'RAW' ? null : service.compose_yaml;
}

/** What the terminal modal needs to attach to a service's container. */
export function terminalTarget(
    service: {
        id: number;
        name: string;
        kind: string;
        compose_yaml: string | null;
        repo_url?: string | null;
        source_type?: string | null;
        container_id?: string | null;
    },
    composeService?: string,
) {
    const parsed = service.kind === 'compose' ? parseComposeServiceNames(pastedCompose(service)) : [];
    return {
        id: service.id,
        name: service.name,
        containerName: service.container_id || `openoxide-svc-${service.id}`,
        composeServices: parsed.map((s) => s.name),
        composeImages: Object.fromEntries(parsed.flatMap((s) => (s.image ? [[s.name, s.image]] : []))),
        composeService,
    };
}
