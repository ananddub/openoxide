import { useState } from 'react';
import { SearchSelect } from '../ui/search-select';
import { parseComposeServiceNames, pastedCompose } from './compose';

const HOST = '__host__';
const OTHER = '__other__';

export interface ContainerHost {
    name: string;
    kind: string;
    compose_yaml: string | null;
    repo_url?: string | null;
    source_type?: string | null;
}

function containerNames(service: ContainerHost): string[] {
    return service.kind === 'compose'
        ? parseComposeServiceNames(pastedCompose(service)).map((s) => s.name)
        : [service.name];
}

export function defaultContainer(service: ContainerHost): string {
    return containerNames(service)[0] ?? '';
}

/** Where a command runs. An empty value is the server itself. */
export function ContainerSelect({
    service,
    value,
    onChange,
}: {
    service: ContainerHost;
    value: string;
    onChange: (value: string) => void;
}) {
    const names = containerNames(service);
    // A stack built from a repository can run services the stored YAML does not list.
    const [other, setOther] = useState(false);
    const custom = service.kind === 'compose' && (other || (value !== '' && !names.includes(value)));
    // A non-compose service has one container, whatever name the schedule was saved under.
    const selected = custom ? OTHER : value === '' ? HOST : service.kind === 'compose' ? value : service.name;
    const label = (name: string) => (service.kind === 'compose' ? name : `${name} container`);

    return (
        <>
            <SearchSelect
                searchable
                aria-label="Container"
                className="bg-background"
                searchPlaceholder="Search containers…"
                value={selected}
                onValueChange={(v) => {
                    setOther(v === OTHER);
                    onChange(v === HOST || v === OTHER ? '' : v);
                }}
                options={[
                    ...names.map((name) => ({ value: name, label: label(name) })),
                    { value: HOST, label: 'Server host' },
                    ...(service.kind === 'compose' ? [{ value: OTHER, label: 'Other service…' }] : []),
                ]}
            />
            {custom && (
                <input
                    value={value}
                    onChange={(e) => onChange(e.target.value)}
                    placeholder="compose service name"
                    aria-label="Compose service name"
                    className="h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm outline-none focus:border-foreground/40"
                />
            )}
        </>
    );
}
