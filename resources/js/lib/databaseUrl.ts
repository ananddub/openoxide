import {
    dbInternalPort,
    SQLD_ADMIN_PORT,
    SQLD_GRPC_PORT,
    type ServerItem,
    type ServiceDetail,
} from '../components/services/types';

const PASSWORD_ALPHABET = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789';

export function generateDatabasePassword(length = 28): string {
    const maxValid = Math.floor(256 / PASSWORD_ALPHABET.length) * PASSWORD_ALPHABET.length;
    const out: string[] = [];
    const buf = new Uint8Array(length * 2);
    while (out.length < length) {
        crypto.getRandomValues(buf);
        for (const byte of buf) {
            if (byte < maxValid) {
                out.push(PASSWORD_ALPHABET[byte % PASSWORD_ALPHABET.length]);
                if (out.length === length) break;
            }
        }
    }
    return out.join('');
}

/** `password` is fetched on demand; without it the URLs omit the credential. */
export function databaseConnection(service: ServiceDetail, servers: ServerItem[], password = '') {
    const kind = (service.db_kind || 'postgres').toLowerCase();
    const isRedis = kind === 'redis';
    const isLibsql = kind === 'libsql';
    const internalPort = dbInternalPort(kind);
    const internalHost = `openoxide-svc-${service.id}`;
    // Redis has no usernames here: the password alone authenticates the `default` user.
    const user = isRedis ? '' : service.db_user || (isLibsql ? 'admin' : 'postgres');
    const name = service.db_name || (isRedis || isLibsql ? '' : 'app');
    // A LibSQL server only has credentials once a password is set.
    const secret = password ? `:${encodeURIComponent(password)}` : '';
    const auth = isLibsql
        ? secret
            ? `${encodeURIComponent(user)}${secret}@`
            : ''
        : user || secret
          ? `${encodeURIComponent(user)}${secret}@`
          : '';
    const publicHost = serverPublicHost(servers.find((s) => s.id === service.server_id));
    const scheme = kind === 'postgres' ? 'postgresql' : isLibsql ? 'http' : kind;
    // The Mongo root user lives in `admin`, not in the application database.
    const path = isRedis || isLibsql ? '' : `/${name}${kind === 'mongodb' ? '?authSource=admin' : ''}`;
    const url = (host: string, port: number) => `${scheme}://${auth}${host}:${port}${path}`;

    return {
        isRedis,
        isLibsql,
        user,
        name,
        internalHost,
        internalPort,
        internalUrl: url(internalHost, internalPort),
        externalHost: publicHost.host,
        externalHostIsPlaceholder: publicHost.placeholder,
        externalUrl: publicHost.host && service.external_port ? url(publicHost.host, service.external_port) : null,
        internalGrpcPort: SQLD_GRPC_PORT,
        internalAdminPort: SQLD_ADMIN_PORT,
    };
}

const PANEL_ONLY_HOSTS = ['host.docker.internal', 'localhost', '127.0.0.1', '::1', '0.0.0.0'];

/** `host.docker.internal` only resolves inside the panel container, so prefer the server's public IP. */
function serverPublicHost(server?: ServerItem): { host: string | null; placeholder: boolean } {
    if (!server) return { host: null, placeholder: false };
    if (server.public_ip) return { host: server.public_ip, placeholder: false };
    if (PANEL_ONLY_HOSTS.includes(server.host.trim().toLowerCase())) {
        return { host: '<server-ip>', placeholder: true };
    }
    return { host: server.host, placeholder: false };
}
