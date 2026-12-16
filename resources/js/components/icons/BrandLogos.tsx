import { cn } from '../../lib/utils';
import activepieces from '../../assets/brands/activepieces.svg';
import ghost from '../../assets/brands/ghost.svg';
import ghostDark from '../../assets/brands/ghost-dark.svg';
import grafana from '../../assets/brands/grafana.svg';
import n8n from '../../assets/brands/n8n.svg';
import n8nDark from '../../assets/brands/n8n-dark.svg';
import nextcloud from '../../assets/brands/nextcloud.svg';
import prometheus from '../../assets/brands/prometheus.svg';
import uptimeKuma from '../../assets/brands/uptime-kuma.svg';
import wordpress from '../../assets/brands/wordpress.svg';
import alma from '../../assets/brands/alma.svg';
import alpine from '../../assets/brands/alpine.svg';
import apache from '../../assets/brands/apache.svg';
import apple from '../../assets/brands/apple.svg';
import appleDark from '../../assets/brands/apple-dark.svg';
import arch from '../../assets/brands/arch.svg';
import bitbucket from '../../assets/brands/bitbucket.svg';
import bun from '../../assets/brands/bun.svg';
import caddy from '../../assets/brands/caddy.svg';
import centos from '../../assets/brands/centos.svg';
import clickhouse from '../../assets/brands/clickhouse.svg';
import clickhouseDark from '../../assets/brands/clickhouse-dark.svg';
import couchdb from '../../assets/brands/couchdb.svg';
import debian from '../../assets/brands/debian.svg';
import deno from '../../assets/brands/deno.svg';
import denoDark from '../../assets/brands/deno-dark.svg';
import docker from '../../assets/brands/docker.svg';
import dotnet from '../../assets/brands/dotnet.svg';
import elasticsearch from '../../assets/brands/elasticsearch.svg';
import fedora from '../../assets/brands/fedora.svg';
import forgejo from '../../assets/brands/forgejo.svg';
import git from '../../assets/brands/git.svg';
import gitea from '../../assets/brands/gitea.svg';
import github from '../../assets/brands/github.svg';
import gitlab from '../../assets/brands/gitlab.svg';
import golang from '../../assets/brands/golang.svg';
import golangDark from '../../assets/brands/golang-dark.svg';
import influxdb from '../../assets/brands/influxdb.svg';
import java from '../../assets/brands/java.svg';
import libsql from '../../assets/brands/libsql.svg';
import linux from '../../assets/brands/linux.svg';
import mariadb from '../../assets/brands/mariadb.svg';
import meilisearch from '../../assets/brands/meilisearch.svg';
import minio from '../../assets/brands/minio.svg';
import mongodb from '../../assets/brands/mongodb.svg';
import mysql from '../../assets/brands/mysql.svg';
import mysqlDark from '../../assets/brands/mysql-dark.svg';
import nginx from '../../assets/brands/nginx.svg';
import nodejs from '../../assets/brands/nodejs.svg';
import php from '../../assets/brands/php.svg';
import phpDark from '../../assets/brands/php-dark.svg';
import postgresql from '../../assets/brands/postgresql.svg';
import python from '../../assets/brands/python.svg';
import qdrant from '../../assets/brands/qdrant.svg';
import rabbitmq from '../../assets/brands/rabbitmq.svg';
import redhat from '../../assets/brands/redhat.svg';
import redis from '../../assets/brands/redis.svg';
import rocky from '../../assets/brands/rocky.svg';
import ruby from '../../assets/brands/ruby.svg';
import rust from '../../assets/brands/rust.svg';
import rustDark from '../../assets/brands/rust-dark.svg';
import surrealdb from '../../assets/brands/surrealdb.svg';
import traefik from '../../assets/brands/traefik.svg';
import ubuntu from '../../assets/brands/ubuntu.svg';
import valkey from '../../assets/brands/valkey.svg';
import valkeyDark from '../../assets/brands/valkey-dark.svg';

interface Props {
    className?: string;
}

/** `dark` is the variant for marks that disappear on a dark surface. */
function logo(title: string, light: string, dark?: string) {
    return function Logo({ className }: Props) {
        const image = (src: string, theme?: string) => (
            <img src={src} alt={title} className={cn('object-contain', className, theme)} />
        );
        if (!dark) return image(light);
        return (
            <>
                {image(light, 'dark:hidden')}
                {image(dark, 'hidden dark:block')}
            </>
        );
    };
}

export const ActivepiecesIcon = logo('Activepieces', activepieces);
export const GhostIcon = logo('Ghost', ghost, ghostDark);
export const GrafanaIcon = logo('Grafana', grafana);
export const N8nIcon = logo('n8n', n8n, n8nDark);
export const NextcloudIcon = logo('Nextcloud', nextcloud);
export const PrometheusIcon = logo('Prometheus', prometheus);
export const UptimeKumaIcon = logo('Uptime Kuma', uptimeKuma);
export const WordpressIcon = logo('WordPress', wordpress);
export const PostgresqlIcon = logo('PostgreSQL', postgresql);
export const MysqlIcon = logo('MySQL', mysql, mysqlDark);
export const MariadbIcon = logo('MariaDB', mariadb);
export const MongodbIcon = logo('MongoDB', mongodb);
export const RedisIcon = logo('Redis', redis);
export const DockerIcon = logo('Docker', docker);
export const NodeIcon = logo('Node.js', nodejs);
export const PythonIcon = logo('Python', python);
export const PhpIcon = logo('PHP', php, phpDark);
export const GoIcon = logo('Go', golang, golangDark);
export const RustIcon = logo('Rust', rust, rustDark);
export const RubyIcon = logo('Ruby', ruby);
export const JavaIcon = logo('Java', java);
export const BunIcon = logo('Bun', bun);
export const DenoIcon = logo('Deno', deno, denoDark);
export const NginxIcon = logo('Nginx', nginx);
export const GitIcon = logo('Git', git);
/** Single-colour mark painted with the surrounding text colour, so it contrasts on any surface or theme. */
function currentColorLogo(title: string, src: string) {
    return function Logo({ className }: Props) {
        const mask = `url(${src}) center / contain no-repeat`;
        return (
            <span
                role="img"
                aria-label={title}
                className={cn('inline-block shrink-0 bg-current', className)}
                style={{ WebkitMask: mask, mask }}
            />
        );
    };
}

export const GithubIcon = currentColorLogo('GitHub', github);
export const GitlabIcon = logo('GitLab', gitlab);

export const LibsqlIcon = logo('LibSQL', libsql);
export const ValkeyIcon = logo('Valkey', valkey, valkeyDark);
export const DotnetIcon = logo('.NET', dotnet);
export const ApacheIcon = logo('Apache', apache);
export const CaddyIcon = logo('Caddy', caddy);
export const TraefikIcon = logo('Traefik', traefik);
export const RabbitmqIcon = logo('RabbitMQ', rabbitmq);
export const ElasticsearchIcon = logo('Elasticsearch', elasticsearch);
export const ClickhouseIcon = logo('ClickHouse', clickhouse, clickhouseDark);
export const MinioIcon = logo('MinIO', minio);
export const MeilisearchIcon = logo('Meilisearch', meilisearch);
export const QdrantIcon = logo('Qdrant', qdrant);
export const CouchdbIcon = logo('CouchDB', couchdb);
export const InfluxdbIcon = logo('InfluxDB', influxdb);
export const SurrealdbIcon = logo('SurrealDB', surrealdb);
export const BitbucketIcon = logo('Bitbucket', bitbucket);
export const GiteaIcon = logo('Gitea', gitea);
export const ForgejoIcon = logo('Forgejo', forgejo);
export const UbuntuIcon = logo('Ubuntu', ubuntu);
export const DebianIcon = logo('Debian', debian);
export const AlpineIcon = logo('Alpine Linux', alpine);
export const FedoraIcon = logo('Fedora', fedora);
export const RockyIcon = logo('Rocky Linux', rocky);
export const AlmaIcon = logo('AlmaLinux', alma);
export const CentosIcon = logo('CentOS', centos);
export const RedhatIcon = logo('Red Hat', redhat);
export const ArchIcon = logo('Arch Linux', arch);
export const AppleIcon = logo('Apple', apple, appleDark);
export const LinuxIcon = logo('Linux', linux);
