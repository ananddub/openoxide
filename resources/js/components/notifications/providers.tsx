import { BellRing, Bird, Mail, Mails, MessageSquare, Smartphone, Webhook, type LucideIcon } from 'lucide-react';
import { cn } from '../../lib/utils';
import { BrandIcon } from '../shared/BrandIcon';

export type ChannelKind =
    | 'slack'
    | 'telegram'
    | 'discord'
    | 'lark'
    | 'smtp'
    | 'resend'
    | 'gotify'
    | 'ntfy'
    | 'mattermost'
    | 'pushover'
    | 'custom'
    | 'sms';

export interface CustomHeader {
    key: string;
    value?: string | null;
}

export interface NotificationEvents {
    app_deploy: boolean;
    app_build_error: boolean;
    database_backup: boolean;
    volume_backup: boolean;
    docker_cleanup: boolean;
    server_threshold: boolean;
    server_status: boolean;
    schedule_failure: boolean;
    certificate: boolean;
}

/** Settings the server returns for editing. Secrets are always absent; see `secrets_set`. */
export interface ChannelConfig {
    from_address?: string | null;
    from_name?: string | null;
    to_addresses?: string | null;
    smtp_host?: string | null;
    smtp_port?: number | null;
    encryption?: string | null;
    username?: string | null;
    channel_id?: string | null;
    from_number?: string | null;
    to_number?: string | null;
    channel?: string | null;
    chat_id?: string | null;
    message_thread_id?: string | null;
    decoration?: boolean | null;
    server_url?: string | null;
    topic?: string | null;
    priority?: number | null;
    retry?: number | null;
    expire?: number | null;
    headers?: CustomHeader[] | null;
    events?: NotificationEvents | null;
}

export interface NotificationChannelItem {
    config: ChannelConfig;
    secrets_set: string[];
    id: number;
    name: string;
    kind: ChannelKind;
    summary: string;
    is_default: boolean;
    last_test_status?: string | null;
    last_tested_at?: string | null;
    created_at?: string;
    updated_at?: string;
}

export const PROVIDERS: {
    id: ChannelKind;
    label: string;
    description: string;
    icon: LucideIcon;
    /** Slug on thesvg.org; providers without one use the bundled icon. */
    slug?: string;
    dark?: boolean;
    /** Single-colour mark, turned white on dark surfaces. */
    mono?: boolean;
    /** No usable logo: a white glyph on this brand colour. */
    badge?: string;
}[] = [
    {
        id: 'slack',
        label: 'Slack',
        description: 'Incoming webhook, or a bot token and channel.',
        icon: MessageSquare,
        slug: 'slack',
    },
    {
        id: 'telegram',
        label: 'Telegram',
        description: 'Messages from a bot to a chat or topic.',
        icon: MessageSquare,
        slug: 'telegram',
    },
    {
        id: 'discord',
        label: 'Discord',
        description: 'Embeds posted through a channel webhook.',
        icon: MessageSquare,
        slug: 'discord',
    },
    {
        id: 'lark',
        label: 'Lark',
        description: 'Cards posted through a bot webhook.',
        icon: Bird,
        badge: 'bg-[#00d6b9]',
    },
    {
        id: 'smtp',
        label: 'Email (SMTP)',
        description: 'Send email alerts over your own SMTP server.',
        icon: Mail,
    },
    {
        id: 'resend',
        label: 'Resend',
        description: 'Email alerts through the Resend API.',
        icon: Mails,
        slug: 'resend',
        dark: true,
    },
    {
        id: 'gotify',
        label: 'Gotify',
        description: 'Push messages to a self-hosted Gotify server.',
        icon: MessageSquare,
        slug: 'gotify',
        mono: true,
    },
    {
        id: 'ntfy',
        label: 'ntfy',
        description: 'Publish to an ntfy topic.',
        icon: MessageSquare,
        slug: 'ntfy',
        mono: true,
    },
    {
        id: 'mattermost',
        label: 'Mattermost',
        description: 'Posts through an incoming webhook.',
        icon: MessageSquare,
        slug: 'mattermost',
        mono: true,
    },
    {
        id: 'pushover',
        label: 'Pushover',
        description: 'Push notifications to your devices.',
        icon: BellRing,
        badge: 'bg-[#249df1]',
    },
    {
        id: 'custom',
        label: 'Custom',
        description: 'POST JSON to any endpoint with your own headers.',
        icon: Webhook,
    },
    {
        id: 'sms',
        label: 'SMS (Telnyx)',
        description: 'Text message alerts powered by Telnyx.',
        icon: Smartphone,
        badge: 'bg-[#00c08b]',
    },
];

export function providerMeta(kind: string) {
    return PROVIDERS.find((p) => p.id === kind) ?? PROVIDERS[0];
}

export const EVENTS: {
    key: keyof NotificationEvents;
    label: string;
    hint?: string;
}[] = [
    { key: 'app_deploy', label: 'App deployed' },
    { key: 'app_build_error', label: 'Build errors' },
    { key: 'database_backup', label: 'Database backups' },
    { key: 'volume_backup', label: 'Volume backups' },
    { key: 'docker_cleanup', label: 'Docker cleanup', hint: 'Not emitted yet' },
    {
        key: 'server_threshold',
        label: 'Server threshold',
        hint: 'Not emitted yet',
    },
    { key: 'server_status', label: 'Server online / offline' },
    { key: 'schedule_failure', label: 'Schedule failures' },
    { key: 'certificate', label: 'Certificates' },
];

export const ALL_EVENTS: NotificationEvents = {
    app_deploy: true,
    app_build_error: true,
    database_backup: true,
    volume_backup: true,
    docker_cleanup: true,
    server_threshold: true,
    server_status: true,
    schedule_failure: true,
    certificate: true,
};

/** The provider's logo from thesvg.org, or a branded badge when it has none. */
export function ProviderIcon({ kind, className }: { kind: string; className?: string }) {
    const { slug, dark, mono, badge, icon: Fallback } = providerMeta(kind);
    if (badge) {
        return (
            <span
                className={cn(
                    'flex size-4 shrink-0 items-center justify-center rounded-[5px] text-white',
                    badge,
                    className,
                )}
            >
                <Fallback className="size-[65%]" />
            </span>
        );
    }
    return <BrandIcon brand={{ slug, dark, mono, fallback: Fallback }} className={className} />;
}
