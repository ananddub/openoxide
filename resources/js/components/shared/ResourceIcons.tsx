import { Key } from 'lucide-react';
import type { ReactNode } from 'react';
import { cn } from '../../lib/utils';
import { GitProviderIcon } from '../icons/GitProviderIcons';
import { RegistryIcon } from './RegistryIcon';
import { ServerOptionIcon } from '../OsLogo';
import { DestinationIcon } from './DestinationIcon';
import type { SearchSelectOption } from '../ui/search-select';

/** A key's theme-tinted tile. `sm` is for dropdown options and inline references. */
export function SshKeyIcon({ size = 'md' }: { size?: 'sm' | 'md' }) {
    return (
        <span
            className={cn(
                'flex shrink-0 items-center justify-center bg-primary/10 text-primary',
                size === 'sm' ? 'size-5 rounded-md' : 'size-9 rounded-lg',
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
    icon: <SshKeyIcon size="sm" />,
});

export const registryOption = (r: Named & { registry_url?: string | null }): SearchSelectOption => ({
    value: String(r.id),
    label: r.name,
    detail: r.registry_url ?? undefined,
    icon: <RegistryIcon url={r.registry_url} />,
});

type AccountFields = {
    account_login?: string | null;
    account_avatar_url?: string | null;
    account_type?: string | null;
};

/** A connected account shows its profile avatar and `@login`; unlinked providers keep their brand icon. */
export const gitProviderOption = (p: Named & { provider_type: string } & AccountFields): SearchSelectOption => ({
    value: String(p.id),
    label: p.account_login ? `@${p.account_login}` : p.name,
    detail: p.account_login ? `${p.name}${p.account_type === 'Organization' ? ' · org' : ''}` : p.provider_type,
    icon: p.account_avatar_url ? (
        <img src={p.account_avatar_url} alt={p.account_login ?? p.name} className="size-4 rounded-full object-cover" />
    ) : (
        <GitProviderIcon kind={p.provider_type} className="size-4" />
    ),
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
