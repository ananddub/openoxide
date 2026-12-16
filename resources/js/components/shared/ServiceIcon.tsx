import { type ReactNode, useState } from 'react';
import { cn } from '../../lib/utils';
import {
    ApacheIcon,
    BitbucketIcon,
    BunIcon,
    CaddyIcon,
    ClickhouseIcon,
    CouchdbIcon,
    DenoIcon,
    DockerIcon,
    DotnetIcon,
    ElasticsearchIcon,
    ForgejoIcon,
    GitIcon,
    GiteaIcon,
    GitlabIcon,
    GoIcon,
    InfluxdbIcon,
    JavaIcon,
    LibsqlIcon,
    MariadbIcon,
    MeilisearchIcon,
    MinioIcon,
    MongodbIcon,
    MysqlIcon,
    NginxIcon,
    NodeIcon,
    PhpIcon,
    PostgresqlIcon,
    PythonIcon,
    QdrantIcon,
    RabbitmqIcon,
    RedisIcon,
    RubyIcon,
    RustIcon,
    SurrealdbIcon,
    TraefikIcon,
    ValkeyIcon,
    ActivepiecesIcon,
    GhostIcon,
    GrafanaIcon,
    N8nIcon,
    NextcloudIcon,
    PrometheusIcon,
    UptimeKumaIcon,
    WordpressIcon,
} from '../icons/BrandLogos';

const LOGOS = {
    postgres: PostgresqlIcon,
    postgresql: PostgresqlIcon,
    pgvector: PostgresqlIcon,
    mariadb: MariadbIcon,
    mysql: MysqlIcon,
    mongo: MongodbIcon,
    mongodb: MongodbIcon,
    redis: RedisIcon,
    valkey: ValkeyIcon,
    libsql: LibsqlIcon,
    sqld: LibsqlIcon,
    docker: DockerIcon,
    node: NodeIcon,
    python: PythonIcon,
    php: PhpIcon,
    golang: GoIcon,
    rust: RustIcon,
    ruby: RubyIcon,
    openjdk: JavaIcon,
    bun: BunIcon,
    deno: DenoIcon,
    dotnet: DotnetIcon,
    nginx: NginxIcon,
    httpd: ApacheIcon,
    caddy: CaddyIcon,
    traefik: TraefikIcon,
    rabbitmq: RabbitmqIcon,
    elasticsearch: ElasticsearchIcon,
    clickhouse: ClickhouseIcon,
    minio: MinioIcon,
    meilisearch: MeilisearchIcon,
    qdrant: QdrantIcon,
    couchdb: CouchdbIcon,
    influxdb: InfluxdbIcon,
    surrealdb: SurrealdbIcon,
    git: GitIcon,
    gitlab: GitlabIcon,
    gitea: GiteaIcon,
    forgejo: ForgejoIcon,
    bitbucket: BitbucketIcon,
    activepieces: ActivepiecesIcon,
    ghost: GhostIcon,
    grafana: GrafanaIcon,
    n8n: N8nIcon,
    nextcloud: NextcloudIcon,
    prometheus: PrometheusIcon,
    'uptime-kuma': UptimeKumaIcon,
    wordpress: WordpressIcon,
};

type Brand = keyof typeof LOGOS;

// Registry templates whose own logo is older or plainer than the bundled mark.
const TEMPLATE_BRANDS: Record<string, Brand> = {
    activepieces: 'activepieces',
    ghost: 'ghost',
    grafana: 'grafana',
    n8n: 'n8n',
    nextcloud: 'nextcloud',
    prometheus: 'prometheus',
    'uptime-kuma': 'uptime-kuma',
    wordpress: 'wordpress',
    clickhouse: 'clickhouse',
    couchdb: 'couchdb',
    'elastic-search': 'elasticsearch',
    forgejo: 'forgejo',
    'gitea-mysql': 'gitea',
    'gitea-postgres': 'gitea',
    'gitea-sqlite': 'gitea',
    'gitlab-ce': 'gitlab',
    influxdb: 'influxdb',
    java: 'openjdk',
    meilisearch: 'meilisearch',
    minio: 'minio',
    nginx: 'nginx',
    qdrant: 'qdrant',
    rabbitmq: 'rabbitmq',
    redis: 'redis',
    surrealdb: 'surrealdb',
    valkey: 'valkey',
};

export function bundledTemplateLogo(templateId: string) {
    const brand = Object.hasOwn(TEMPLATE_BRANDS, templateId) ? TEMPLATE_BRANDS[templateId] : undefined;
    return brand ? LOGOS[brand] : undefined;
}

export interface ServiceIconSource {
    kind: 'app' | 'compose' | 'database';
    name?: string | null;
    db_kind?: string | null;
    image?: string | null;
    repo_url?: string | null;
    /** The language or framework found in the source at the last deploy. */
    runtime?: string | null;
    template_id?: string | null;
    template_logo?: string | null;
    compose_yaml?: string | null;
}

// Names that say what a container does, not which product it is.
const GENERIC_NAMES = new Set(['api', 'app', 'backend', 'db', 'database', 'frontend', 'server', 'web', 'worker']);

/** `ghcr.io/acme/postgres:${TAG:-17-alpine}` → `postgres`. */
function imageName(image?: string | null) {
    if (!image || image.startsWith('build:')) return undefined;
    const resolved = image.replace(/\$\{[^}]*?(?::?-([^}]*))?\}/g, '$1');
    return resolved.split('@')[0].split('/').pop()?.split(':')[0].toLowerCase();
}

function brandForName(name?: string): Brand | undefined {
    if (!name) return undefined;
    return (Object.keys(LOGOS) as Brand[]).find((brand) => name === brand || name.startsWith(`${brand}-`));
}

function iconSlug(value?: string | null) {
    const slug = value
        ?.toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '');
    return slug && !GENERIC_NAMES.has(slug) ? slug : undefined;
}

function composeImageNames(yaml?: string | null) {
    return Array.from(yaml?.matchAll(/^\s+image:\s*["']?([^\s"'#]+)/gm) ?? [], (match) => imageName(match[1]));
}

function bundledLogo({ kind, name, db_kind, image, repo_url, template_id }: ServiceIconSource) {
    const fromTemplate = template_id ? bundledTemplateLogo(template_id) : undefined;
    if (fromTemplate) return fromTemplate;

    const brand = brandForName(imageName(image)) ?? (kind === 'database' ? brandForName(db_kind?.toLowerCase()) : null);
    if (brand) return LOGOS[brand];

    if (kind === 'app' && repo_url) return GitIcon;

    const named = template_id ? undefined : brandForName(iconSlug(name));
    return named && named !== 'docker' && named !== 'git' ? LOGOS[named] : undefined;
}

/** Remote icons to try in order, most specific first. */
function remoteIconUrls({ name, image, template_id, compose_yaml }: ServiceIconSource) {
    const composeImages = composeImageNames(compose_yaml).filter((slug) => !brandForName(slug));
    const slugs = [template_id, imageName(image), name, ...composeImages].map(iconSlug).filter((slug) => slug != null);

    return [...new Set(slugs)].flatMap((slug) => [
        `https://cdn.jsdelivr.net/gh/glincker/thesvg@main/public/icons/${slug}/default.svg`,
        `https://cdn.jsdelivr.net/gh/homarr-labs/dashboard-icons/svg/${slug}.svg`,
    ]);
}

// Outlives the component, so a remount goes straight to the URL that worked instead of retrying 404s.
const resolvedUrls = new Map<string, string>();

function SourceIcon({ service, className }: { service: ServiceIconSource; className?: string }) {
    const [failedUrls, setFailedUrls] = useState<string[]>([]);
    const size = cn('size-5 shrink-0', className);
    const Bundled = bundledLogo(service);
    if (Bundled) return <Bundled className={size} />;

    const { template_id: templateId, template_logo: logo } = service;
    const templateLogoUrl =
        templateId && logo
            ? `/templates/${encodeURIComponent(templateId)}/logos/${encodeURIComponent(logo)}`
            : undefined;
    const candidates = [templateLogoUrl, ...remoteIconUrls(service)].filter((candidate) => candidate != null);
    const cacheKey = candidates.join(' ');
    const url = [resolvedUrls.get(cacheKey), ...candidates].find(
        (candidate) => candidate && !failedUrls.includes(candidate),
    );
    if (url) {
        return (
            <img
                key={url}
                src={url}
                alt=""
                decoding="sync"
                referrerPolicy="no-referrer"
                onLoad={() => resolvedUrls.set(cacheKey, url)}
                onError={() => {
                    resolvedUrls.delete(cacheKey);
                    setFailedUrls((failed) => [...failed, url]);
                }}
                className={cn('object-contain', size)}
            />
        );
    }

    // A stack made only of stock images has no product icon of its own.
    const Fallback = composeImageNames(service.compose_yaml).map(brandForName).find(Boolean);
    if (Fallback) {
        const Logo = LOGOS[Fallback];
        return <Logo className={size} />;
    }

    return (
        <svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 512 512" aria-hidden="true" className={size}>
            <path
                d="M501.4 212.3c-11.5-8-38-11-58.6-7-2.4-20-13.5-37.5-32.7-53l-11-8-7.7 11.5c-9.6 15-14.4 36-13 56 .5 7 2.9 19.5 10.1 30.5-6.7 4-20.7 9-38.9 9H2.3l-1 4c-3.4 20-3.4 82.5 36 130.5 29.8 36.5 74 55 132.1 55 125.9 0 219.1-60.5 262.8-170 17.3.5 54.3 0 73-37.5.5-1 1.4-3 4.8-10.5l1.9-4zM280 71.3h-52.8v50H280zm0 60h-52.8v50H280zm-62.5 0h-52.8v50h52.8zm-62.4 0h-52.8v50h52.8zm-62.5 60H39.8v50h52.8zm62.5 0h-52.8v50h52.8zm62.4 0h-52.8v50h52.8zm62.5 0h-52.8v50H280zm62.4 0h-52.8v50h52.8z"
                fill="#2396ed"
            />
        </svg>
    );
}

// Detected runtimes whose own mark is not in the icon set under that name.
const RUNTIME_ALIASES: Record<string, string> = {
    axum: 'rust',
    dockerfile: 'docker',
    node: 'nodejs',
    rails: 'ruby-on-rails',
    sinatra: 'ruby',
    static: 'html5',
    vite: 'vite',
};

const RUNTIME_LOGOS: Record<string, Brand> = {
    bun: 'bun',
    deno: 'deno',
    docker: 'docker',
    dotnet: 'dotnet',
    go: 'golang',
    java: 'openjdk',
    nodejs: 'node',
    php: 'php',
    python: 'python',
    ruby: 'ruby',
    rust: 'rust',
};

function runtimeSlug(runtime?: string | null) {
    const slug = iconSlug(runtime);
    return slug ? (RUNTIME_ALIASES[slug] ?? slug) : undefined;
}

/** The language or framework mark for a detected runtime, drawn before the source icon is. */
function RuntimeIcon({ slug, size, fallback }: { slug: string; size: string; fallback: ReactNode }) {
    const [failed, setFailed] = useState(false);
    if (Object.hasOwn(RUNTIME_LOGOS, slug)) {
        const Logo = LOGOS[RUNTIME_LOGOS[slug]];
        return <Logo className={size} />;
    }
    if (failed) return fallback;
    return (
        <img
            src={`https://thesvg.org/icons/${encodeURIComponent(slug)}/default.svg`}
            alt=""
            decoding="async"
            referrerPolicy="no-referrer"
            onError={() => setFailed(true)}
            className={cn('object-contain', size)}
        />
    );
}

/** The detected language or framework of an app, else its source, template logo, or best available image. */
export function ServiceIcon({ service, className }: { service: ServiceIconSource; className?: string }) {
    const slug = service.kind === 'app' ? runtimeSlug(service.runtime) : undefined;
    const source = <SourceIcon service={service} className={className} />;
    if (!slug) return source;
    return <RuntimeIcon key={slug} slug={slug} size={cn('size-5 shrink-0', className)} fallback={source} />;
}
