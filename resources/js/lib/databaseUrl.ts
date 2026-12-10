import { dbInternalPort, type ServerItem, type ServiceDetail } from '../components/services/types';

export function databaseConnection(service: ServiceDetail, servers: ServerItem[]) {
    const kind = (service.db_kind || 'postgres').toLowerCase();
    const isRedis = kind === 'redis';
    const isLibsql = kind === 'libsql';
    const internalPort = dbInternalPort(kind);
    const internalHost = `openoxide-svc-${service.id}`;
    const user = service.db_user || (isRedis || isLibsql ? '' : 'postgres');
    const name = service.db_name || (isRedis || isLibsql ? '' : 'app');
    const password = service.db_password || '';
    const secret = password ? `:${encodeURIComponent(password)}` : '';
    const auth = user || secret ? `${encodeURIComponent(user)}${secret}@` : '';
    const scheme = kind === 'postgres' ? 'postgresql' : kind;
    // The Mongo root user lives in `admin`, not in the application database.
    const path = isRedis || isLibsql ? '' : `/${name}${kind === 'mongodb' ? '?authSource=admin' : ''}`;
    const externalHost = servers.find((s) => s.id === service.server_id)?.host ?? null;
    const url = (host: string, port: number) => `${scheme}://${auth}${host}:${port}${path}`;

    return {
        isRedis,
        isLibsql,
        user,
        name,
        internalHost,
        internalPort,
        internalUrl: url(internalHost, internalPort),
        externalHost,
        externalUrl: externalHost && service.external_port ? url(externalHost, service.external_port) : null,
    };
}
