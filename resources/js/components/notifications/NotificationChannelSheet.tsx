import { useForm, useHttp } from '@inertiajs/react';
import { Bot, Check, Eye, EyeOff, Link2, Lock, LockKeyhole, LockOpen, Plus, Trash2, X } from 'lucide-react';
import { type FormEvent, type ReactNode, useState } from 'react';
import { connectionTestFeedback } from '../../lib/connectionTest';
import { TestConnectionButton } from '../shared/TestConnectionButton';
import { FormErrors } from '../shared/FormErrors';
import { Disclosure, SHEET_INPUT_CLS as INPUT_CLS, SheetField, SwitchRow } from '../shared/SheetFields';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import {
    ALL_EVENTS,
    type ChannelKind,
    EVENTS,
    type NotificationChannelItem,
    type NotificationEvents,
    PROVIDERS,
    ProviderIcon,
    providerMeta,
} from './providers';
import { SearchSelect } from '../ui/search-select';
import { iconOption } from '../shared/OptionIcons';

type HeaderRow = { key: string; value: string };

const PRIORITIES: Partial<Record<ChannelKind, { value: string; label: string }[]>> = {
    gotify: Array.from({ length: 10 }, (_, i) => ({
        value: String(i + 1),
        label: `${i + 1}${i === 4 ? ' (default)' : ''}`,
    })),
    ntfy: [
        { value: '1', label: '1 · Min' },
        { value: '2', label: '2 · Low' },
        { value: '3', label: '3 · Default' },
        { value: '4', label: '4 · High' },
        { value: '5', label: '5 · Max' },
    ],
    pushover: [
        { value: '-2', label: '-2 · Lowest' },
        { value: '-1', label: '-1 · Low' },
        { value: '0', label: '0 · Normal' },
        { value: '1', label: '1 · High' },
        { value: '2', label: '2 · Emergency' },
    ],
};

const DEFAULT_PRIORITY: Partial<Record<ChannelKind, string>> = {
    gotify: '5',
    ntfy: '3',
    pushover: '0',
};

type SlackMode = 'webhook' | 'bot';

const SLACK_MODES = [
    { value: 'webhook', label: 'Webhook URL', icon: Link2 },
    { value: 'bot', label: 'Bot Token + Channel ID', icon: Bot },
];

const ENCRYPTIONS = [
    { value: 'starttls', label: 'STARTTLS (587)', icon: LockKeyhole },
    { value: 'tls', label: 'TLS / SSL (465)', icon: Lock },
    { value: 'none', label: 'None', icon: LockOpen },
];

function numberOrNull(value: string) {
    const parsed = Number(value);
    return value.trim() !== '' && Number.isFinite(parsed) ? parsed : null;
}

type ChannelFormProps = {
    editing: NotificationChannelItem | null;
    onClose: () => void;
};

// The Sheet stays mounted and unkeyed so it can animate; the form mounts with the popup, so it starts fresh per open.
export function NotificationChannelSheet({ open, ...props }: ChannelFormProps & { open: boolean }) {
    return (
        <Sheet open={open} onOpenChange={(o) => !o && props.onClose()}>
            <SheetContent>
                <ChannelForm {...props} />
            </SheetContent>
        </Sheet>
    );
}

function ChannelForm({ editing, onClose }: ChannelFormProps) {
    const [modalTestResult, setModalTestResult] = useState<{
        ok: boolean;
        message: string;
    } | null>(null);
    const [shown, setShown] = useState<Record<string, boolean>>({});
    const modalTestHttp = useHttp();
    const config = editing?.config;
    const saved = editing?.secrets_set ?? [];
    const [slackMode, setSlackMode] = useState<SlackMode>(
        saved.includes('bot_token') && !saved.includes('webhook_url') ? 'bot' : 'webhook',
    );
    const [cleared, setCleared] = useState<string[]>([]);
    const [clearedHeaders, setClearedHeaders] = useState<string[]>([]);

    const { data, setData, processing, errors, transform, post, patch } = useForm({
        name: editing?.name ?? '',
        kind: (editing?.kind ?? 'slack') as ChannelKind,
        is_default: editing?.is_default ?? false,
        // secrets: always start blank
        api_key: '',
        password: '',
        bot_token: '',
        webhook_url: '',
        app_token: '',
        access_token: '',
        api_token: '',
        user_key: '',
        // settings
        from_address: config?.from_address ?? '',
        from_name: config?.from_name ?? '',
        to_addresses: config?.to_addresses ?? '',
        smtp_host: config?.smtp_host ?? '',
        smtp_port: String(config?.smtp_port ?? 587),
        encryption: config?.encryption ?? 'starttls',
        username: config?.username ?? '',
        channel_id: config?.channel_id ?? '',
        from_number: config?.from_number ?? '',
        to_number: config?.to_number ?? '',
        channel: config?.channel ?? '',
        chat_id: config?.chat_id ?? '',
        message_thread_id: config?.message_thread_id ?? '',
        decoration: config?.decoration ?? true,
        server_url: config?.server_url ?? '',
        topic: config?.topic ?? '',
        priority: config?.priority == null ? '' : String(config.priority),
        retry: config?.retry == null ? '' : String(config.retry),
        expire: config?.expire == null ? '' : String(config.expire),
        headers: (config?.headers ?? []).map((h) => ({
            key: h.key,
            value: '',
        })) as HeaderRow[],
        events: (config?.events ?? ALL_EVENTS) as NotificationEvents,
    });

    const provider = providerMeta(data.kind);
    // Saved secrets belong to the saved provider; switching provider means entering them again.
    const keeps = (name: string) => !!editing && editing.kind === data.kind && saved.includes(name);

    const isBot = data.kind === 'slack' && slackMode === 'bot';
    const isWebhook = data.kind === 'slack' && slackMode === 'webhook';

    const clearSecrets = () => {
        const unused = isBot ? ['webhook_url'] : isWebhook ? ['bot_token'] : [];
        return [...cleared.filter((name) => !data[name as keyof typeof data]), ...unused];
    };

    const buildConfig = () => ({
        clear_secrets: clearSecrets(),
        api_key: data.api_key || null,
        password: data.password || null,
        bot_token: isWebhook ? null : data.bot_token || null,
        webhook_url: isBot ? null : data.webhook_url || null,
        app_token: data.app_token || null,
        access_token: data.access_token || null,
        api_token: data.api_token || null,
        user_key: data.user_key || null,
        from_address: data.from_address || null,
        from_name: data.from_name || null,
        to_addresses: data.to_addresses || null,
        smtp_host: data.smtp_host || null,
        smtp_port: Number(data.smtp_port) || 587,
        encryption: data.encryption || 'starttls',
        username: data.username || null,
        channel_id: isWebhook ? null : data.channel_id || null,
        from_number: data.from_number || null,
        to_number: data.to_number || null,
        channel: isBot ? null : data.channel || null,
        chat_id: data.chat_id || null,
        message_thread_id: data.message_thread_id || null,
        decoration: data.decoration,
        server_url: data.server_url || null,
        topic: data.topic || null,
        priority:
            numberOrNull(data.priority) ?? (DEFAULT_PRIORITY[data.kind] ? Number(DEFAULT_PRIORITY[data.kind]) : null),
        retry: numberOrNull(data.retry),
        expire: numberOrNull(data.expire),
        headers:
            data.kind === 'custom'
                ? data.headers
                      .filter((h) => h.key.trim())
                      .map((h) => ({
                          key: h.key.trim(),
                          value: h.value || null,
                          clear: !h.value && clearedHeaders.includes(h.key.trim()),
                      }))
                : null,
        events: data.events,
    });

    const handleTestInSheet = () => {
        setModalTestResult(null);
        modalTestHttp.setData({
            kind: data.kind,
            channel_id: editing?.id ?? null,
            config: buildConfig(),
        });
        void modalTestHttp.post(
            '/notification-channels/test',
            connectionTestFeedback({
                strictSuccess: true,
                onResult: setModalTestResult,
            }),
        );
    };

    const submit = (e?: FormEvent) => {
        e?.preventDefault();
        transform((form) => ({
            name: form.name,
            kind: form.kind,
            is_default: form.is_default,
            config: buildConfig(),
        }));
        const options = {
            preserveScroll: true,
            preserveState: true,
            onSuccess: () => onClose(),
        };
        if (editing) {
            patch(`/notification-channels/${editing.id}`, options);
        } else {
            post('/notification-channels', options);
        }
    };

    const text = (
        name:
            | 'from_address'
            | 'from_name'
            | 'smtp_port'
            | 'to_addresses'
            | 'smtp_host'
            | 'username'
            | 'channel_id'
            | 'from_number'
            | 'to_number'
            | 'channel'
            | 'chat_id'
            | 'message_thread_id'
            | 'server_url'
            | 'topic'
            | 'retry'
            | 'expire',
        label: string,
        extra: {
            placeholder?: string;
            optional?: boolean;
            hint?: ReactNode;
            type?: string;
        } = {},
    ) => (
        <SheetField label={label} optional={extra.optional} hint={extra.hint}>
            <input
                type={extra.type ?? 'text'}
                placeholder={extra.placeholder}
                value={data[name]}
                onChange={(e) => setData(name, e.target.value)}
                className={`${INPUT_CLS} font-mono`}
            />
        </SheetField>
    );

    const secret = (
        name:
            | 'api_key'
            | 'password'
            | 'bot_token'
            | 'webhook_url'
            | 'app_token'
            | 'access_token'
            | 'api_token'
            | 'user_key',
        label: string,
        extra: { placeholder?: string; optional?: boolean; hint?: ReactNode } = {},
    ) => {
        const stored = keeps(name);
        const removing = cleared.includes(name);
        const kept = stored && !removing;
        const visible = shown[name];
        return (
            <SheetField
                label={kept ? `${label} (saved — blank to keep)` : label}
                optional={extra.optional && !kept}
                hint={extra.hint}
            >
                <div className="relative">
                    <input
                        type={visible ? 'text' : 'password'}
                        autoComplete="new-password"
                        placeholder={kept ? '••••••••' : extra.placeholder}
                        value={data[name]}
                        onChange={(e) => setData(name, e.target.value)}
                        className={`${INPUT_CLS} pr-9 font-mono`}
                    />
                    <button
                        type="button"
                        aria-label={visible ? 'Hide value' : 'Show value'}
                        onClick={() => setShown((s) => ({ ...s, [name]: !s[name] }))}
                        className="absolute top-1/2 right-2.5 -translate-y-1/2 text-muted-foreground hover:text-foreground"
                    >
                        {visible ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                    </button>
                </div>
                {stored && extra.optional && !data[name] && (
                    <div className="mt-1.5">
                        {toggle('Remove the saved value', removing, (v) =>
                            setCleared(v ? [...cleared, name] : cleared.filter((n) => n !== name)),
                        )}
                    </div>
                )}
            </SheetField>
        );
    };

    const priority = (label = 'Priority') => {
        const options = PRIORITIES[data.kind] ?? [];
        return (
            <SheetField label={label}>
                <SearchSelect
                    aria-label={label}
                    value={data.priority || DEFAULT_PRIORITY[data.kind] || ''}
                    onValueChange={(v) => setData('priority', v)}
                    options={options.map((o) => ({ value: o.value, label: o.label }))}
                />
            </SheetField>
        );
    };

    const toggle = (label: string, checked: boolean, onChange: (v: boolean) => void, hint?: string) => (
        <label className="flex cursor-pointer items-center gap-2.5 text-xs text-foreground select-none">
            <Checkbox checked={checked} onCheckedChange={(v) => onChange(!!v)} />
            <span>
                {label}
                {hint && <span className="ml-1.5 text-[11px] text-muted-foreground">{hint}</span>}
            </span>
        </label>
    );

    const setHeader = (index: number, patch: Partial<HeaderRow>) =>
        setData(
            'headers',
            data.headers.map((row, i) => (i === index ? { ...row, ...patch } : row)),
        );

    const hasSavedValue = (key: string) =>
        saved.includes('headers') && !!editing?.config.headers?.some((h) => h.key === key.trim());

    const pair = (...children: ReactNode[]) => <div className="flex flex-col gap-4">{children}</div>;

    // Optional overrides stay tucked away unless the saved channel already uses one.
    const advanced = (names: (keyof typeof data)[], ...children: ReactNode[]) => (
        <Disclosure defaultOpen={!!editing && names.some((n) => !!data[n] || keeps(n))}>{children}</Disclosure>
    );

    const webhookHint = 'Treated as a secret; it is never shown again after saving.';

    const connectionFields = (
        <div className="flex flex-col gap-4">
            {data.kind === 'slack' && (
                <>
                    <SheetField label="Connect with">
                        <SearchSelect
                            aria-label="Connect with"
                            value={slackMode}
                            onValueChange={(v) => {
                                setSlackMode(v as SlackMode);
                                setModalTestResult(null);
                            }}
                            options={SLACK_MODES.map((m) => iconOption(m.value, m.label, m.icon))}
                        />
                    </SheetField>
                    {slackMode === 'webhook' ? (
                        <>
                            {secret('webhook_url', 'Webhook URL', {
                                placeholder: 'https://hooks.slack.com/services/…',
                                hint: webhookHint,
                            })}
                            {advanced(
                                ['channel'],
                                text('channel', 'Channel', {
                                    placeholder: '#ops',
                                    optional: true,
                                    hint: 'Leave blank for the webhook default.',
                                }),
                            )}
                        </>
                    ) : (
                        <>
                            {secret('bot_token', 'Bot Token', {
                                placeholder: 'xoxb-…',
                                hint: 'Slack app Bot User OAuth Token.',
                            })}
                            {text('channel_id', 'Channel ID', { placeholder: 'C01234567' })}
                        </>
                    )}
                </>
            )}

            {data.kind === 'telegram' && (
                <>
                    {secret('bot_token', 'Bot Token', { placeholder: '123456:ABC-DEF…' })}
                    {pair(
                        text('chat_id', 'Chat ID', { placeholder: '-1001234567890' }),
                        text('message_thread_id', 'Thread ID', {
                            optional: true,
                            placeholder: 'Forum topic',
                        }),
                    )}
                </>
            )}

            {data.kind === 'discord' && (
                <>
                    {secret('webhook_url', 'Webhook URL', {
                        placeholder: 'https://discord.com/api/webhooks/…',
                        hint: webhookHint,
                    })}
                    <SwitchRow
                        label="Emoji decoration"
                        hint="Decorate messages with emoji."
                        checked={data.decoration}
                        onChange={(v) => setData('decoration', v)}
                    />
                </>
            )}

            {data.kind === 'lark' &&
                secret('webhook_url', 'Webhook URL', {
                    placeholder: 'https://open.larksuite.com/open-apis/bot/v2/hook/…',
                    hint: webhookHint,
                })}

            {data.kind === 'smtp' && (
                <>
                    {pair(
                        text('smtp_host', 'SMTP server', {
                            placeholder: 'smtp.example.com',
                        }),
                        text('smtp_port', 'SMTP port', {
                            placeholder: '587',
                            type: 'number',
                        }),
                    )}
                    <SheetField label="Encryption">
                        <SearchSelect
                            aria-label="Encryption"
                            value={data.encryption}
                            onValueChange={(v) => setData('encryption', v)}
                            options={ENCRYPTIONS.map((o) => iconOption(o.value, o.label, o.icon))}
                        />
                    </SheetField>
                    {pair(
                        text('username', 'Username', { optional: true }),
                        secret('password', 'Password', { optional: true }),
                    )}
                    {pair(
                        text('from_address', 'From address', {
                            placeholder: 'alerts@example.com',
                        }),
                        text('from_name', 'From name', {
                            placeholder: 'OpenOxide',
                            optional: true,
                        }),
                    )}
                    {text('to_addresses', 'To addresses', {
                        placeholder: 'a@b.com, c@d.com',
                        hint: 'Separate several recipients with commas.',
                    })}
                </>
            )}

            {data.kind === 'resend' && (
                <>
                    {secret('api_key', 'API Key', { placeholder: 're_…' })}
                    {pair(
                        text('from_address', 'From address', {
                            placeholder: 'alerts@example.com',
                        }),
                        text('from_name', 'From name', {
                            placeholder: 'OpenOxide',
                            optional: true,
                        }),
                    )}
                    {text('to_addresses', 'To addresses', {
                        placeholder: 'a@b.com, c@d.com',
                        hint: 'Separate several recipients with commas.',
                    })}
                </>
            )}

            {data.kind === 'gotify' && (
                <>
                    {text('server_url', 'Server URL', {
                        placeholder: 'https://gotify.example.com',
                    })}
                    {pair(secret('app_token', 'App Token'), priority())}
                    <SwitchRow
                        label="Emoji decoration"
                        hint="Decorate messages with emoji."
                        checked={data.decoration}
                        onChange={(v) => setData('decoration', v)}
                    />
                </>
            )}

            {data.kind === 'ntfy' && (
                <>
                    {pair(
                        text('server_url', 'Server URL', {
                            placeholder: 'https://ntfy.sh',
                        }),
                        text('topic', 'Topic', { placeholder: 'openoxide-alerts' }),
                    )}
                    {priority()}
                    {advanced(
                        ['access_token'],
                        secret('access_token', 'Access Token', {
                            optional: true,
                            hint: 'Only for protected topics.',
                        }),
                    )}
                </>
            )}

            {data.kind === 'mattermost' && (
                <>
                    {secret('webhook_url', 'Webhook URL', {
                        placeholder: 'https://mattermost.example.com/hooks/…',
                        hint: webhookHint,
                    })}
                    {advanced(
                        ['channel'],
                        text('channel', 'Channel', {
                            placeholder: 'town-square',
                            optional: true,
                        }),
                    )}
                </>
            )}

            {data.kind === 'pushover' && (
                <>
                    {pair(secret('api_token', 'API Token'), secret('user_key', 'User Key'))}
                    {priority()}
                    {data.priority === '2' &&
                        pair(
                            text('retry', 'Retry (s)', {
                                placeholder: '30',
                                type: 'number',
                                optional: true,
                            }),
                            text('expire', 'Expire (s)', {
                                placeholder: '3600',
                                type: 'number',
                                optional: true,
                            }),
                        )}
                </>
            )}

            {data.kind === 'custom' && (
                <>
                    {secret('webhook_url', 'Endpoint URL', {
                        placeholder: 'https://example.com/hooks/openoxide',
                        hint: 'Receives a JSON POST with title, message and event.',
                    })}
                    <SheetField
                        label="Headers"
                        optional
                        hint={
                            editing && editing.kind === 'custom' ? 'Leave a saved value blank to keep it.' : undefined
                        }
                    >
                        <div className="flex flex-col gap-2">
                            {data.headers.map((row, index) => (
                                <div key={index} className="flex flex-col gap-1.5">
                                    <div className="flex items-center gap-2">
                                        <input
                                            aria-label="Header name"
                                            placeholder="Authorization"
                                            value={row.key}
                                            onChange={(e) => setHeader(index, { key: e.target.value })}
                                            className={`${INPUT_CLS} font-mono`}
                                        />
                                        <input
                                            aria-label="Header value"
                                            type="password"
                                            autoComplete="new-password"
                                            placeholder={
                                                hasSavedValue(row.key) && !clearedHeaders.includes(row.key.trim())
                                                    ? '••••••••'
                                                    : 'value'
                                            }
                                            value={row.value}
                                            onChange={(e) => setHeader(index, { value: e.target.value })}
                                            className={`${INPUT_CLS} font-mono`}
                                        />
                                        <Button
                                            type="button"
                                            variant="ghost"
                                            size="icon"
                                            aria-label="Remove header"
                                            className="size-8 shrink-0 text-muted-foreground"
                                            onClick={() =>
                                                setData(
                                                    'headers',
                                                    data.headers.filter((_, i) => i !== index),
                                                )
                                            }
                                        >
                                            <Trash2 className="size-3.5" />
                                        </Button>
                                    </div>
                                    {hasSavedValue(row.key) &&
                                        !row.value &&
                                        toggle('Remove the saved value', clearedHeaders.includes(row.key.trim()), (v) =>
                                            setClearedHeaders(
                                                v
                                                    ? [...clearedHeaders, row.key.trim()]
                                                    : clearedHeaders.filter((k) => k !== row.key.trim()),
                                            ),
                                        )}
                                </div>
                            ))}
                            <Button
                                type="button"
                                variant="outline"
                                className="h-8 w-fit gap-1.5 text-xs"
                                onClick={() => setData('headers', [...data.headers, { key: '', value: '' }])}
                            >
                                <Plus className="size-3.5" /> Add header
                            </Button>
                        </div>
                    </SheetField>
                </>
            )}

            {data.kind === 'sms' && (
                <>
                    {secret('api_key', 'Telnyx API Key', { placeholder: 'KEY…' })}
                    <div className="flex flex-col gap-4">
                        {text('from_number', 'From number', {
                            placeholder: '+15555550100',
                        })}
                        {text('to_number', 'To number', { placeholder: '+15555550123' })}
                    </div>
                </>
            )}
        </div>
    );

    return (
        <>
            <SheetHeader>
                <SheetTitle>{editing ? `Edit ${editing.name}` : 'New notification channel'}</SheetTitle>
                <SheetDescription>
                    {editing
                        ? `Update ${provider.label} settings.`
                        : 'Pick a provider, then choose which events it receives.'}
                </SheetDescription>
            </SheetHeader>

            <form
                id="notification-channel-form"
                onSubmit={submit}
                className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6"
            >
                <div className="flex flex-col gap-4">
                    <SheetField label="Provider">
                        <SearchSelect
                            aria-label="Provider"
                            searchPlaceholder="Search providers…"
                            value={data.kind}
                            onValueChange={(v) => {
                                setData('kind', v as ChannelKind);
                                setModalTestResult(null);
                            }}
                            searchable
                            options={PROVIDERS.map((p) => ({
                                value: p.id,
                                label: p.label,
                                icon: <ProviderIcon kind={p.id} className="size-4" />,
                            }))}
                        />
                    </SheetField>

                    <SheetField label="Channel Name">
                        <input
                            autoFocus
                            required
                            placeholder="e.g. Ops alerts"
                            value={data.name}
                            onChange={(e) => setData('name', e.target.value)}
                            className={INPUT_CLS}
                        />
                    </SheetField>
                </div>
                <p className="-mt-2 text-[11px] leading-snug text-muted-foreground">{provider.description}</p>

                {connectionFields}

                <SheetField label="Send alerts for">
                    <div className="flex flex-col gap-2">
                        {EVENTS.map((event) => (
                            <SwitchRow
                                key={event.key}
                                label={event.label}
                                checked={data.events[event.key]}
                                onChange={(v) => setData('events', { ...data.events, [event.key]: v })}
                            />
                        ))}
                    </div>
                </SheetField>

                {modalTestResult && (
                    <div
                        className={`flex items-start gap-2 rounded-lg border px-3 py-2 text-xs ${
                            modalTestResult.ok
                                ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-700 dark:text-emerald-400'
                                : 'border-rose-500/30 bg-rose-500/10 text-rose-700 dark:text-rose-400'
                        }`}
                    >
                        {modalTestResult.ok ? (
                            <Check className="mt-0.5 size-3.5 shrink-0" />
                        ) : (
                            <X className="mt-0.5 size-3.5 shrink-0" />
                        )}
                        <span>{modalTestResult.message}</span>
                    </div>
                )}

                <SwitchRow
                    label="Default channel"
                    hint="Also gets alerts no channel is subscribed to."
                    checked={data.is_default}
                    onChange={(v) => setData('is_default', v)}
                />
            </form>

            <FormErrors errors={errors} />
            <SheetFooter className="justify-between">
                <TestConnectionButton testing={modalTestHttp.processing} onClick={handleTestInSheet} />
                <Button
                    type="submit"
                    form="notification-channel-form"
                    disabled={processing || !data.name.trim()}
                    className="h-10 px-5"
                >
                    {processing ? (editing ? 'Saving…' : 'Creating…') : editing ? 'Save changes' : 'Create'}
                </Button>
            </SheetFooter>
        </>
    );
}
