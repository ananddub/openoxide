import { router } from '@inertiajs/react';
import { Check, Copy, Dices, Eye, EyeOff, RefreshCw } from 'lucide-react';
import { useEffect, useState } from 'react';
import { generateDatabasePassword } from '../../lib/databaseUrl';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { Button } from '../ui/button';
import { Switch } from '../ui/switch';
import { SlidingGroup } from '../ListKit';

const nodeOf = (node?: string) => (!node || node === 'standalone' ? 'primary' : node);

import { SettingsSheet, SheetField, SheetGroup } from './SettingsSheet';
import { BuildFields, useBuildForm } from './BuildFields';
import { baseUpdatePayload, INPUT_CLS, type ServerItem, type ServiceDetail } from './types';
import { copyText } from '../../lib/clipboard';
import { databaseConnection } from '../../lib/databaseUrl';
import { fetchServiceSecrets } from '../../lib/serviceSecrets';

export function BuildSettingsSheet({
    service,
    open,
    onOpenChange,
}: {
    service: ServiceDetail;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const form = useBuildForm(service, open);
    const [saving, setSaving] = useState(false);

    const handleSave = () => {
        setSaving(true);
        router.patch(
            `/services/${service.id}`,
            { ...baseUpdatePayload(service), ...form.payload() },
            {
                preserveScroll: true,
                onSuccess: () => onOpenChange(false),
                onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to save build settings'),
                onFinish: () => setSaving(false),
            },
        );
    };

    return (
        <SettingsSheet
            title="Build Configuration"
            description="The builder that turns your code into an image, and its options."
            open={open}
            onOpenChange={onOpenChange}
            footer={
                <Button type="button" onClick={handleSave} disabled={saving} className="h-8 gap-1.5 px-4 text-xs">
                    {saving ? 'Saving…' : 'Save changes'}
                </Button>
            }
        >
            <BuildFields form={form} />
        </SettingsSheet>
    );
}

function CopyButton({ value, load, label }: { value?: string; load?: () => Promise<string>; label: string }) {
    const [copied, setCopied] = useState(false);
    const copy = async () => {
        let text = value;
        try {
            text ??= await load?.();
        } catch {
            toast.error(`Could not load ${label.toLowerCase()}`);
            return;
        }
        if (!text || !(await copyText(text))) return;
        setCopied(true);
        toast.success(`${label} copied`);
        setTimeout(() => setCopied(false), 1500);
    };
    return (
        <button
            type="button"
            onClick={copy}
            title={`Copy ${label.toLowerCase()}`}
            aria-label={`Copy ${label.toLowerCase()}`}
            className="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
        >
            {copied ? (
                <Check className="size-3.5 text-emerald-700 dark:text-emerald-400" />
            ) : (
                <Copy className="size-3.5" />
            )}
        </button>
    );
}

function ReadOnlyField({ label, value }: { label: string; value: string }) {
    return (
        <SheetField label={label}>
            <div className="flex h-9 items-center gap-1 rounded-md border border-border bg-muted/20 pr-1.5 pl-3">
                <span className="min-w-0 flex-1 truncate font-mono text-sm text-foreground" title={value}>
                    {value}
                </span>
                <CopyButton value={value} label={label} />
            </div>
        </SheetField>
    );
}

function PortTile({ label, value }: { label: string; value: number }) {
    return (
        <div className="flex items-center gap-1 rounded-lg border border-border bg-muted/20 py-1.5 pr-1.5 pl-3">
            <div className="flex min-w-0 flex-1 flex-col">
                <span className="text-[11px] text-muted-foreground">{label}</span>
                <span className="font-mono text-xs text-foreground">{value}</span>
            </div>
            <CopyButton value={String(value)} label={`${label} port`} />
        </div>
    );
}

function InfoRows({ rows }: { rows: { label: string; value: string }[] }) {
    return (
        <dl className="divide-y divide-border rounded-lg border border-border bg-muted/20">
            {rows.map(({ label, value }) => (
                <div key={label} className="flex items-center gap-3 py-1.5 pr-2 pl-3">
                    <dt className="w-20 shrink-0 text-xs text-muted-foreground">{label}</dt>
                    <dd className="min-w-0 flex-1 truncate font-mono text-xs text-foreground" title={value}>
                        {value}
                    </dd>
                    <CopyButton value={value} label={label} />
                </div>
            ))}
        </dl>
    );
}

/** Pass `load` for a value that must stay off the page until the user reveals or copies it. */
export function SecretCredential({
    label,
    value,
    load,
    className,
}: {
    label: string;
    value?: string;
    load?: () => Promise<string>;
    className?: string;
}) {
    const [show, setShow] = useState(false);
    const [loaded, setLoaded] = useState<string | null>(null);
    const secret = value ?? loaded;
    const toggle = async () => {
        if (!show && secret === null && load) {
            try {
                setLoaded(await load());
            } catch {
                toast.error(`Could not load ${label.toLowerCase()}`);
                return;
            }
        }
        setShow((v) => !v);
    };
    return (
        <div className={cn('flex flex-col gap-1.5', className)}>
            <span className="text-xs font-semibold text-foreground">{label}</span>
            <div className="flex items-center gap-1 rounded-lg border border-border bg-muted/20 py-1 pr-1.5 pl-3">
                <span
                    className="min-w-0 flex-1 truncate font-mono text-xs text-foreground"
                    title={show ? (secret ?? undefined) : undefined}
                >
                    {show ? secret : '•'.repeat(24)}
                </span>
                <button
                    type="button"
                    onClick={toggle}
                    title={show ? 'Hide' : 'Reveal'}
                    aria-label={show ? 'Hide secret' : 'Show secret'}
                    className="flex size-6 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                >
                    {show ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                </button>
                <CopyButton value={secret ?? value} load={load} label={label} />
            </div>
        </div>
    );
}

export function DatabaseCredentialsSheet({
    service,
    servers,
    open,
    onOpenChange,
}: {
    service: ServiceDetail;
    servers: ServerItem[];
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const {
        isRedis,
        isLibsql,
        user: dbUser,
        name: dbName,
        internalHost,
        internalPort,
        externalHost,
        externalHostIsPlaceholder,
        externalUrl,
        internalGrpcPort,
        internalAdminPort,
    } = databaseConnection(service, servers);

    const [extPort, setExtPort] = useState(service.external_port ? String(service.external_port) : '');
    // null: untouched, so the saved password is kept and was never sent to this page.
    const [newPassword, setNewPassword] = useState<string | null>(null);
    const [newUser, setNewUser] = useState(dbUser);
    const [grpcPort, setGrpcPort] = useState(service.external_grpc_port ? String(service.external_grpc_port) : '');
    const [adminPort, setAdminPort] = useState(service.external_admin_port ? String(service.external_admin_port) : '');
    const [sqldNode, setSqldNode] = useState<string>(nodeOf(service.sqld_node));
    const [primaryUrl, setPrimaryUrl] = useState(service.sqld_primary_url || '');
    const [namespaces, setNamespaces] = useState(service.enable_namespaces);
    const [command, setCommand] = useState(service.start_command || '');
    const [saving, setSaving] = useState(false);
    const [showPassword, setShowPassword] = useState(false);

    useEffect(() => {
        setExtPort(service.external_port ? String(service.external_port) : '');
        setNewPassword(null);
        setShowPassword(false);
        setNewUser(dbUser);
        setGrpcPort(service.external_grpc_port ? String(service.external_grpc_port) : '');
        setAdminPort(service.external_admin_port ? String(service.external_admin_port) : '');
        setSqldNode(nodeOf(service.sqld_node));
        setPrimaryUrl(service.sqld_primary_url || '');
        setNamespaces(service.enable_namespaces);
        setCommand(service.start_command || '');
        // Live container stats give `service` a new identity constantly; resetting on that would discard edits.
        // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [open, service.id]);

    const saveCredentials = () => {
        setSaving(true);
        router.patch(
            `/services/${service.id}`,
            {
                ...baseUpdatePayload(service),
                ...(newPassword === null ? {} : { db_password: newPassword || null }),
                external_port: extPort.trim() ? Number(extPort.trim()) : null,
                ...(isLibsql
                    ? {
                          db_user: newUser.trim() || null,
                          external_grpc_port: grpcPort.trim() ? Number(grpcPort.trim()) : null,
                          external_admin_port: adminPort.trim() ? Number(adminPort.trim()) : null,
                          sqld_node: sqldNode,
                          sqld_primary_url: sqldNode === 'replica' ? primaryUrl.trim() : '',
                          enable_namespaces: namespaces,
                          start_command: command.trim() || null,
                      }
                    : {}),
            },
            {
                preserveScroll: true,
                onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to update database credentials'),
                onFinish: () => setSaving(false),
            },
        );
    };

    const portInput = (label: string, value: string, set: (v: string) => void, placeholder: number) => (
        <SheetField label={label}>
            <input
                type="text"
                inputMode="numeric"
                maxLength={5}
                value={value}
                onChange={(e) => set(e.target.value.replace(/\D/g, ''))}
                placeholder={String(placeholder)}
                className={cn(INPUT_CLS, 'font-mono')}
            />
        </SheetField>
    );

    const internalRows = [
        { label: 'Host', value: internalHost },
        ...(isLibsql ? [] : [{ label: 'Port', value: String(internalPort) }]),
        ...(isRedis || isLibsql ? [] : [{ label: 'User', value: dbUser || 'default' }]),
        ...(isRedis || isLibsql ? [] : [{ label: 'Database', value: dbName }]),
    ];

    const savedPassword = async () =>
        service.has_db_password ? (await fetchServiceSecrets(service.id)).db_password : '';
    const currentPassword = async () => newPassword ?? (await savedPassword());
    const urlWithPassword = (key: 'internalUrl' | 'externalUrl') => async () =>
        databaseConnection(service, servers, await currentPassword())[key] ?? '';
    const revealPassword = async () => {
        if (!showPassword && newPassword === null) {
            try {
                setNewPassword(await savedPassword());
            } catch {
                toast.error('Could not load the password');
                return;
            }
        }
        setShowPassword((v) => !v);
    };

    const passwordActions = [
        {
            label: 'Generate random password',
            icon: <Dices className="size-3.5" />,
            onClick: () => {
                setNewPassword(generateDatabasePassword());
                setShowPassword(true);
            },
        },
        {
            label: showPassword ? 'Hide password' : 'Show password',
            icon: showPassword ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />,
            onClick: revealPassword,
        },
        {
            label: 'Copy password',
            icon: <Copy className="size-3.5" />,
            onClick: async () => {
                try {
                    const password = await currentPassword();
                    if (password && (await copyText(password))) toast.success('Password copied');
                } catch {
                    toast.error('Could not load the password');
                }
            },
        },
    ];

    return (
        <SettingsSheet
            title="Credentials"
            description="How apps and the internet reach this database."
            open={open}
            onOpenChange={onOpenChange}
            footer={
                <Button type="button" onClick={saveCredentials} disabled={saving} className="h-8 gap-1.5 px-4 text-xs">
                    {saving && <RefreshCw className="size-3.5 animate-spin" />}
                    Save changes
                </Button>
            }
        >
            <SheetGroup title="Access" divider={false}>
                <div className="flex flex-col gap-4">
                    {isLibsql && (
                        <SheetField label="User">
                            <input
                                value={newUser}
                                onChange={(e) => setNewUser(e.target.value)}
                                placeholder="admin"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    )}
                    <SheetField
                        label="Password"
                        hint={
                            newPassword || (newPassword === null && service.has_db_password)
                                ? 'Redeploy after saving to apply a new password.'
                                : isLibsql
                                  ? 'Empty means no authentication.'
                                  : 'Not set yet. Generate one, or redeploy to create it.'
                        }
                    >
                        <div className="relative">
                            <input
                                type={showPassword ? 'text' : 'password'}
                                autoComplete="new-password"
                                value={newPassword ?? ''}
                                onChange={(e) => setNewPassword(e.target.value)}
                                placeholder={
                                    newPassword === null && service.has_db_password
                                        ? '•'.repeat(12)
                                        : isLibsql
                                          ? 'No authentication'
                                          : 'Not set'
                                }
                                className={cn(INPUT_CLS, 'pr-24 font-mono')}
                            />
                            <div className="absolute top-1/2 right-1.5 flex -translate-y-1/2 items-center gap-0.5">
                                {passwordActions.map(({ label, icon, onClick }) => (
                                    <button
                                        key={label}
                                        type="button"
                                        title={label}
                                        aria-label={label}
                                        onClick={onClick}
                                        className="flex size-7 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted/50 hover:text-foreground"
                                    >
                                        {icon}
                                    </button>
                                ))}
                            </div>
                        </div>
                    </SheetField>
                </div>
            </SheetGroup>

            <SheetGroup title="Internal" description="Apps on the same server's Docker network." divider={false}>
                <div className="flex flex-col gap-3">
                    <InfoRows rows={internalRows} />
                    {isLibsql && (
                        <div className="grid grid-cols-3 gap-2">
                            <PortTile label="HTTP" value={internalPort} />
                            <PortTile label="gRPC" value={internalGrpcPort} />
                            <PortTile label="Admin" value={internalAdminPort} />
                        </div>
                    )}
                    <SecretCredential label="Connection URL" load={urlWithPassword('internalUrl')} />
                </div>
            </SheetGroup>

            <SheetGroup
                title="External"
                description="Public access. Leave ports empty to keep the database internal."
                divider={false}
            >
                <div className="flex flex-col gap-4">
                    {isLibsql ? (
                        <>
                            {externalHost && <ReadOnlyField label="Host" value={externalHost} />}
                            <div className="grid grid-cols-3 gap-3">
                                {portInput('HTTP', extPort, setExtPort, internalPort)}
                                {portInput('gRPC', grpcPort, setGrpcPort, internalGrpcPort)}
                                {portInput('Admin', adminPort, setAdminPort, internalAdminPort)}
                            </div>
                        </>
                    ) : (
                        <div className="grid grid-cols-[minmax(0,1fr)_7rem] items-start gap-3">
                            {externalHost && <ReadOnlyField label="Host" value={externalHost} />}
                            <div className={externalHost ? undefined : 'col-span-2'}>
                                {portInput('Port', extPort, setExtPort, internalPort)}
                            </div>
                        </div>
                    )}
                    {externalHostIsPlaceholder && (
                        <p className="-mt-2 text-xs text-muted-foreground">
                            Replace <code>&lt;server-ip&gt;</code> with the address you reach this server at.
                        </p>
                    )}
                    {externalUrl ? (
                        <SecretCredential label="Connection URL" load={urlWithPassword('externalUrl')} />
                    ) : (
                        <p className="text-xs text-muted-foreground">Not exposed. Set a port and save to get a URL.</p>
                    )}
                </div>
            </SheetGroup>

            {isLibsql && (
                <SheetGroup title="Server" description="Applied on the next deploy." divider={false}>
                    <div className="flex flex-col gap-4">
                        <SheetField label="Node">
                            <SlidingGroup
                                role="radiogroup"
                                aria-label="Node"
                                activeKey={sqldNode}
                                pillClassName="bg-card shadow-[0_1px_1.5px_rgba(0,0,0,0.12)]"
                                className="grid h-9 grid-cols-2 items-center gap-0.5 rounded-lg border border-border bg-muted/50 p-0.5"
                            >
                                {(
                                    [
                                        ['primary', 'Primary'],
                                        ['replica', 'Replica'],
                                    ] as const
                                ).map(([value, label]) => (
                                    <button
                                        key={value}
                                        type="button"
                                        role="radio"
                                        aria-checked={sqldNode === value}
                                        data-active={sqldNode === value}
                                        onClick={() => setSqldNode(value)}
                                        className={cn(
                                            'relative z-10 h-full cursor-pointer rounded-md text-sm transition-colors duration-200 outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
                                            sqldNode === value
                                                ? 'font-medium text-foreground'
                                                : 'text-muted-foreground hover:text-foreground',
                                        )}
                                    >
                                        {label}
                                    </button>
                                ))}
                            </SlidingGroup>
                        </SheetField>
                        {sqldNode === 'replica' && (
                            <SheetField label="Primary URL">
                                <input
                                    required
                                    value={primaryUrl}
                                    onChange={(e) => setPrimaryUrl(e.target.value)}
                                    placeholder="http://primary:5001"
                                    className={cn(INPUT_CLS, 'font-mono')}
                                />
                            </SheetField>
                        )}
                        <div className="flex items-center justify-between gap-4 rounded-lg border border-border px-3 py-2.5">
                            <div className="min-w-0">
                                <div className="text-sm font-medium">Multi-tenant namespaces</div>
                                <p className="text-xs text-muted-foreground">
                                    Serve many isolated databases from one node.
                                </p>
                            </div>
                            <Switch
                                checked={namespaces}
                                onCheckedChange={setNamespaces}
                                aria-label="Multi-tenant namespaces"
                            />
                        </div>
                        <SheetField label="Command" hint="Run with sh -c. Empty uses the default sqld command.">
                            <input
                                value={command}
                                onChange={(e) => setCommand(e.target.value)}
                                placeholder="sqld --db-path iku.db --http-listen-addr 0.0.0.0:8080 ..."
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </SheetField>
                    </div>
                </SheetGroup>
            )}
        </SettingsSheet>
    );
}
