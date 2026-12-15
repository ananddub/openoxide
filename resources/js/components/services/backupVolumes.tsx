import { Database, HardDrive } from 'lucide-react';
import { composeVolumes, parseComposeServiceNames, pastedCompose } from '../shared/compose';
import { ServiceIcon } from '../shared/ServiceIcon';
import { type SearchSelectOption } from '../ui/search-select';
import { type ServiceDetail, type ServiceMountItem } from './types';

export const databaseDataDir = (serviceId: number) => `/opt/openoxide/db/${serviceId}/data`;

/** Everything the backup job accepts: named volumes, and a database's own data directory. */
export function volumeOptions(service: ServiceDetail, mounts: ServiceMountItem[]): SearchSelectOption[] {
    const options = new Map<string, SearchSelectOption>();
    if (service.kind === 'database') {
        const value = databaseDataDir(service.id);
        options.set(value, {
            value,
            label: 'Database data directory',
            icon: <Database className="size-4 text-muted-foreground" />,
        });
    }
    if (service.kind === 'compose') {
        const yaml = pastedCompose(service);
        const images = new Map(parseComposeServiceNames(yaml).map((s) => [s.name, s.image]));
        for (const v of composeVolumes(yaml, service.id)) {
            options.set(v.name, {
                value: v.name,
                label: v.service ? `${v.key} · ${v.service}:${v.target}` : v.key,
                icon: v.service ? (
                    <ServiceIcon
                        key={v.name}
                        service={{
                            kind: 'compose',
                            name: v.service,
                            image: images.get(v.service),
                        }}
                        className="size-4"
                    />
                ) : (
                    <HardDrive className="size-4 text-muted-foreground" />
                ),
            });
        }
    }
    for (const m of mounts) {
        if (m.mount_type.toLowerCase() === 'volume' && !options.has(m.source)) {
            options.set(m.source, {
                value: m.source,
                label: `${m.source} · ${m.target}`,
                icon: <HardDrive className="size-4 text-muted-foreground" />,
            });
        }
    }
    return [...options.values()];
}
