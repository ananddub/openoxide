import { Key } from 'lucide-react';
import type { ReactNode } from 'react';
import { cn } from '../../lib/utils';
import { GitProviderIcon } from '../icons/GitProviderIcons';
import { RegistryIcon } from './RegistryIcon';
import { ServerOptionIcon } from '../OsLogo';
import { DestinationIcon } from './DestinationIcon';
import type { SearchSelectOption } from '../ui/search-select';

const KEY_COLORS = [
    'bg-sky-500/10 text-sky-600 dark:text-sky-400',
    'bg-emerald-500/10 text-emerald-600 dark:text-emerald-400',
    'bg-amber-500/10 text-amber-600 dark:text-amber-400',
    'bg-purple-500/10 text-purple-600 dark:text-purple-400',
    'bg-rose-500/10 text-rose-600 dark:text-rose-400',
    'bg-teal-500/10 text-teal-600 dark:text-teal-400',
    'bg-indigo-500/10 text-indigo-600 dark:text-indigo-400',
    'bg-orange-500/10 text-orange-600 dark:text-orange-400',
];

/** A key's coloured tile, stable per key id. `sm` is for dropdown options and inline references. */
export function SshKeyIcon({ id, size = 'md' }: { id: number; size?: 'sm' | 'md' }) {
    return (
        <span
            className={cn(
                'flex shrink-0 items-center justify-center',
                size === 'sm' ? 'size-5 rounded-md' : 'size-9 rounded-lg',
                KEY_COLORS[id % KEY_COLORS.length],
            )}
        >
            <Key className={size === 'sm' ? 'size-3' : 'size-4'} />
        </span>
    );
}

type Named = { id: number; name: string };

export const serverOption = (s: Named & { host?: string; os_info?: string | null }): SearchSelectOption => ({
    value: String(s.id),
    label: s.name,
    detail: s.host,
    icon: <ServerOptionIcon server={s} />,
});

export const sshKeyOption = (k: Named): SearchSelectOption => ({
    value: String(k.id),
    label: k.name,
    icon: <SshKeyIcon id={k.id} size="sm" />,
});

export const registryOption = (r: Named & { registry_url?: string | null }): SearchSelectOption => ({
    value: String(r.id),
    label: r.name,
    detail: r.registry_url ?? undefined,
    icon: <RegistryIcon url={r.registry_url} />,
});

export const gitProviderOption = (p: Named & { provider_type: string }): SearchSelectOption => ({
    value: String(p.id),
    label: p.name,
    detail: p.provider_type,
    icon: <GitProviderIcon kind={p.provider_type} className="size-4" />,
});

export const destinationOption = (d: Named & { provider?: string | null; bucket?: string }): SearchSelectOption => ({
    value: String(d.id),
    label: d.name,
    detail: d.bucket,
    icon: <DestinationIcon provider={d.provider} />,
});

/** A server named inside another resource's card or table row. */
export function ServerRef({
    server,
    fallback,
    children,
}: {
    server?: { os_info?: string | null } | null;
    fallback?: ReactNode;
    children?: ReactNode;
}) {
    if (!server) return <>{fallback}</>;
    return (
        <span className="inline-flex min-w-0 max-w-full items-center gap-1.5 align-middle">
            <ServerOptionIcon server={server} />
            <span className="truncate" title={typeof children === 'string' ? children : undefined}>
                {children}
            </span>
        </span>
    );
}
