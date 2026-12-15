import { router } from '@inertiajs/react';
import {
    CheckCircle2,
    Dices,
    KeyRound,
    List,
    Loader2,
    LockOpen,
    Pencil,
    Plug,
    Plus,
    ShieldCheck,
    TriangleAlert,
    X,
} from 'lucide-react';
import { type ReactNode, useMemo, useState } from 'react';
import { csrfToken } from '../../lib/csrfToken';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import { ServiceIcon } from '../shared/ServiceIcon';
import { Button } from '../ui/button';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { Switch } from '../ui/switch';
import { INPUT_CLS, type ServerItem, type ServiceDetail, type ServiceDomainItem } from './types';

const CUSTOM = '__custom__';

/** sslip.io resolves a name to the IP written inside it, so only a public IPv4 works. */
function publicIpv4(host: string | null | undefined): string | null {
    const parts = host?.trim().split('.') ?? [];
    if (parts.length !== 4 || !parts.every((p) => /^\d{1,3}$/.test(p) && Number(p) <= 255)) return null;
    const [a, b] = parts.map(Number);
    const reserved =
        a === 0 ||
        a === 10 ||
        a === 127 ||
        a >= 224 ||
        (a === 169 && b === 254) ||
        (a === 172 && b >= 16 && b <= 31) ||
        (a === 192 && b === 168);
    return reserved ? null : parts.map(Number).join('.');
}

/** The IP a domain must point at: the server's own public host, else the panel's for the local host. */
function serverPublicIp(server: ServerItem | undefined): string | null {
    if (!server) return null;
    return (
        publicIpv4(server.public_ip) ??
        publicIpv4(server.host) ??
        (server.is_local ? publicIpv4(window.location.hostname) : null)
    );
}

export interface DomainValidation {
    valid: boolean;
    resolved_ips: string[];
    expected_ip: string | null;
    message: string;
}

export function deleteDomain(id: number, onSuccess?: () => void) {
    router.delete(`/service-domains/${id}`, {
        preserveScroll: true,
        onSuccess,
    });
}

function IconButton({
    label,
    onClick,
    disabled,
    children,
}: {
    label: string;
    onClick: () => void;
    disabled?: boolean;
    children: ReactNode;
}) {
    return (
        <Button
            type="button"
            variant="ghost"
            size="icon"
            aria-label={label}
            title={label}
            onClick={onClick}
            disabled={disabled}
            className="size-7 shrink-0 rounded-[5px] text-muted-foreground hover:text-foreground"
        >
            {children}
        </Button>
    );
}

function Field({ label, hint, children }: { label: string; hint?: ReactNode; children: ReactNode }) {
    return (
        <div className="flex min-w-0 flex-col gap-1.5">
            <span className="text-xs font-medium text-foreground">{label}</span>
            {children}
            {hint && <span className="text-[11px] leading-snug text-muted-foreground">{hint}</span>}
        </div>
    );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="flex flex-col gap-3 border-t pt-4 first:border-t-0 first:pt-0">
            <h3 className="text-[11px] font-semibold tracking-wide text-muted-foreground uppercase">{title}</h3>
            {children}
        </section>
    );
}

function ToggleRow({
    label,
    hint,
    checked,
    onCheckedChange,
    disabled,
}: {
    label: string;
    hint: string;
    checked: boolean;
    onCheckedChange: (checked: boolean) => void;
    disabled?: boolean;
}) {
    return (
        <div className="flex items-center justify-between gap-3 rounded-lg border px-3 py-2.5">
            <div className="flex flex-col gap-0.5">
                <span className="text-xs font-medium text-foreground">{label}</span>
                <span className="text-[11px] leading-snug text-muted-foreground">{hint}</span>
            </div>
            <Switch aria-label={label} checked={checked} onCheckedChange={onCheckedChange} disabled={disabled} />
        </div>
    );
}

interface DomainFormProps {
    service: ServiceDetail;
    servers: ServerItem[];
    domain: ServiceDomainItem | null;
    defaultServiceName?: string;
    onClose: () => void;
}

export function DomainSheet({
    open,
    onOpenChange,
    ...form
}: Omit<DomainFormProps, 'onClose'> & {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent side="right" className="gap-0 p-0">
                <DomainForm {...form} onClose={() => onOpenChange(false)} />
            </SheetContent>
        </Sheet>
    );
}

// Mounted only while the sheet is shown, so every opening starts from the saved values.
function DomainForm({ service, servers, domain, defaultServiceName, onClose }: DomainFormProps) {
    const composeYaml = pastedCompose(service);
    const composeServices = useMemo(
        () => (service.kind === 'compose' ? parseComposeServiceNames(composeYaml) : []),
        [service.kind, composeYaml],
    );
    // A single-service stack needs no choosing.
    const initialService = domain
        ? domain.service_name || ''
        : (composeServices.find((s) => s.name === defaultServiceName)?.name ??
          (composeServices.length === 1 ? composeServices[0].name : ''));
    const preset = domain ? undefined : composeServices.find((s) => s.name === initialService);

    const [host, setHost] = useState(domain?.host ?? '');
    const [path, setPath] = useState(domain?.path || '/');
    const [port, setPort] = useState(() => String(domain?.port || preset?.containerPorts[0] || service.port || 3000));
    const [https, setHttps] = useState(domain?.https ?? false);
    const [certType, setCertType] = useState(domain?.certificate_type || 'letsencrypt');
    const [stripPath, setStripPath] = useState(domain?.strip_path ?? false);
    const [internalPath, setInternalPath] = useState(domain?.internal_path ?? '');
    const [resolver, setResolver] = useState(domain?.custom_cert_resolver ?? '');
    const [useEntrypoint, setUseEntrypoint] = useState(!!domain?.custom_entrypoint);
    const [entrypoint, setEntrypoint] = useState(domain?.custom_entrypoint ?? '');
    const [middlewares, setMiddlewares] = useState(() => domain?.middlewares?.split(',').filter(Boolean) ?? []);
    const [middleware, setMiddleware] = useState('');
    const [serviceName, setServiceName] = useState(initialService);
    const [saving, setSaving] = useState(false);
    const [validating, setValidating] = useState(false);
    const [validation, setValidation] = useState<DomainValidation | null>(null);
    const [customService, setCustomService] = useState(
        () => !!domain?.service_name && !composeServices.some((s) => s.name === domain.service_name),
    );
    const [customPort, setCustomPort] = useState(false);

    const composeService = composeServices.find((s) => s.name === serviceName);
    const ports = composeService?.containerPorts ?? [];
    const pickService = !customService && composeServices.length > 0;
    const pickPort = !customPort && ports.includes(Number(port));
    const serverIp = serverPublicIp(servers.find((s) => s.id === service.server_id));
    const canStrip = !['', '/'].includes(path.trim());

    const withPendingMiddleware = () => {
        const name = middleware.trim();
        return name && !middlewares.includes(name) ? [...middlewares, name] : middlewares;
    };
    const addMiddleware = () => {
        setMiddlewares(withPendingMiddleware());
        setMiddleware('');
    };

    const selectService = (name: string) => {
        if (name === CUSTOM) {
            setCustomService(true);
            return;
        }
        setServiceName(name);
        setCustomPort(false);
        const first = composeServices.find((s) => s.name === name)?.containerPorts[0];
        if (first) setPort(String(first));
    };

    const generateHost = () => {
        const prefix = Math.random().toString(16).slice(2, 8);
        setHost(`${prefix}-${serverIp!.replaceAll('.', '-')}.sslip.io`);
        setValidation(null);
    };

    const validateHost = async () => {
        setValidating(true);
        setValidation(null);
        try {
            const response = await fetch(`/services/${service.id}/domains/validate`, {
                method: 'POST',
                credentials: 'same-origin',
                headers: {
                    'Content-Type': 'application/json',
                    Accept: 'application/json',
                    'X-Requested-With': 'XMLHttpRequest',
                    'X-XSRF-TOKEN': csrfToken(),
                },
                body: JSON.stringify({
                    host: host.trim(),
                    server_id: service.server_id,
                }),
            });
            if (!response.ok) {
                const body = await response.json().catch(() => null);
                const error = body?.errors?.host?.[0] ?? body?.message ?? 'Could not validate the domain.';
                setValidation({
                    valid: false,
                    resolved_ips: [],
                    expected_ip: null,
                    message: String(error),
                });
                return;
            }
            setValidation((await response.json()) as DomainValidation);
        } catch {
            toast.error('Could not validate the domain');
        } finally {
            setValidating(false);
        }
    };

    const saveDomain = () => {
        if (!host.trim()) {
            toast.error('Host is required');
            return;
        }
        if (https && certType === 'custom' && !resolver.trim()) {
            toast.error('Resolver name is required for a custom certificate');
            return;
        }
        if (useEntrypoint && !entrypoint.trim()) {
            toast.error('Entrypoint name is required');
            return;
        }
        setSaving(true);
        const payload = {
            host: host.trim(),
            path: path.trim() || '/',
            port: Number(port) || 3000,
            https,
            certificate_type: certType,
            strip_path: stripPath && canStrip,
            internal_path: internalPath.trim() || null,
            custom_cert_resolver: certType === 'custom' ? resolver.trim() || null : null,
            custom_entrypoint: useEntrypoint ? entrypoint.trim() : null,
            middlewares: withPendingMiddleware(),
            service_name: serviceName.trim() || null,
        };
        const url = domain ? `/service-domains/${domain.id}` : `/services/${service.id}/domains`;
        const method = domain ? 'patch' : 'post';
        router[method](url, payload, {
            preserveScroll: true,
            onSuccess: () => onClose(),
            onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to save domain'),
            onFinish: () => setSaving(false),
        });
    };

    return (
        <>
            <SheetHeader>
                <SheetTitle>{domain ? 'Edit Domain' : 'New Domain'}</SheetTitle>
                <SheetDescription>Configure hostname, path routing and TLS termination.</SheetDescription>
            </SheetHeader>
            <div className="flex flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                <Section title="Route">
                    {service.kind === 'compose' && (
                        <Field label="Compose Service">
                            {pickService ? (
                                <SearchSelect
                                    searchable
                                    aria-label="Compose service"
                                    searchPlaceholder="Search services…"
                                    placeholder="Select a service"
                                    value={serviceName}
                                    onValueChange={selectService}
                                    options={[
                                        ...composeServices.map((s) => ({
                                            value: s.name,
                                            label: s.name,
                                            detail: s.image,
                                            icon: (
                                                <ServiceIcon
                                                    key={s.name}
                                                    service={{
                                                        kind: 'compose',
                                                        name: s.name,
                                                        image: s.image,
                                                    }}
                                                    className="size-4"
                                                />
                                            ),
                                        })),
                                        {
                                            value: CUSTOM,
                                            label: 'Custom name…',
                                            icon: <Pencil className="size-4 text-muted-foreground" />,
                                        },
                                    ]}
                                />
                            ) : (
                                <div className="flex items-center gap-1">
                                    <input
                                        aria-label="Compose service name"
                                        value={serviceName}
                                        onChange={(e) => setServiceName(e.target.value)}
                                        placeholder="web"
                                        className={cn(INPUT_CLS, 'font-mono')}
                                    />
                                    {composeServices.length > 0 && (
                                        <IconButton
                                            label="Choose from services"
                                            onClick={() => setCustomService(false)}
                                        >
                                            <List className="size-4" />
                                        </IconButton>
                                    )}
                                </div>
                            )}
                        </Field>
                    )}
                    <Field
                        label="Host"
                        hint={
                            !serverIp &&
                            'Generating needs a server with a public IPv4 address (set OPENOXIDE_PUBLIC_IP for the local host).'
                        }
                    >
                        <div className="flex h-9 items-center gap-0.5 rounded-md border border-input bg-card pr-1 transition-colors focus-within:border-foreground/40 focus-within:ring-2 focus-within:ring-ring/30">
                            <input
                                aria-label="Host"
                                value={host}
                                onChange={(e) => {
                                    setHost(e.target.value);
                                    setValidation(null);
                                }}
                                placeholder="app.example.com"
                                className="h-full min-w-0 flex-1 bg-transparent px-3 font-mono text-sm text-foreground outline-none placeholder:text-muted-foreground"
                            />
                            <IconButton label="Generate sslip.io domain" onClick={generateHost} disabled={!serverIp}>
                                <Dices className="size-4" />
                            </IconButton>
                            <IconButton
                                label="Validate DNS"
                                onClick={validateHost}
                                disabled={!host.trim() || validating}
                            >
                                {validating ? (
                                    <Loader2 className="size-4 animate-spin" />
                                ) : validation?.valid ? (
                                    <CheckCircle2 className="size-4 text-emerald-600" />
                                ) : (
                                    <ShieldCheck className={cn('size-4', validation && 'text-amber-600')} />
                                )}
                            </IconButton>
                        </div>
                        {validation && (
                            <div
                                role="status"
                                className={cn(
                                    'flex items-start gap-2 text-[11px] leading-snug',
                                    validation.valid
                                        ? 'text-emerald-700 dark:text-emerald-400'
                                        : 'text-amber-700 dark:text-amber-400',
                                )}
                            >
                                {validation.valid ? (
                                    <CheckCircle2 className="mt-px size-3.5 shrink-0" />
                                ) : (
                                    <TriangleAlert className="mt-px size-3.5 shrink-0" />
                                )}
                                <span className="min-w-0 break-words">
                                    {validation.message}
                                    {!validation.valid && validation.expected_ip && (
                                        <span className="block font-mono">
                                            DNS A record: {host.trim()} → {validation.expected_ip}
                                        </span>
                                    )}
                                </span>
                            </div>
                        )}
                    </Field>
                    <Field label="Container Port" hint="The port your application listens on inside the container.">
                        {pickPort ? (
                            <SearchSelect
                                searchable
                                aria-label="Container port"
                                searchPlaceholder="Search ports…"
                                value={port}
                                onValueChange={(v) => (v === CUSTOM ? setCustomPort(true) : setPort(v))}
                                options={[
                                    ...ports.map((p) => ({
                                        value: String(p),
                                        label: String(p),
                                        icon: <Plug className="size-4 text-muted-foreground" />,
                                    })),
                                    {
                                        value: CUSTOM,
                                        label: 'Custom port…',
                                        icon: <Pencil className="size-4 text-muted-foreground" />,
                                    },
                                ]}
                            />
                        ) : (
                            <input
                                aria-label="Container port"
                                type="number"
                                min={1}
                                max={65535}
                                value={port}
                                onChange={(e) => {
                                    setCustomPort(true);
                                    setPort(e.target.value);
                                }}
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        )}
                    </Field>
                </Section>

                <Section title="Path">
                    <div className="grid grid-cols-2 gap-3">
                        <Field label="Path" hint="Public prefix this route matches.">
                            <input
                                aria-label="Path"
                                value={path}
                                onChange={(e) => setPath(e.target.value)}
                                placeholder="/"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </Field>
                        <Field label="Internal Path" hint="Prefix your app expects to receive.">
                            <input
                                aria-label="Internal Path"
                                value={internalPath}
                                onChange={(e) => setInternalPath(e.target.value)}
                                placeholder="/"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </Field>
                    </div>
                    <ToggleRow
                        label="Strip Path"
                        hint={
                            canStrip
                                ? 'Remove the public path before forwarding to the app.'
                                : 'Set a path other than / to enable.'
                        }
                        checked={stripPath && canStrip}
                        onCheckedChange={setStripPath}
                        disabled={!canStrip}
                    />
                </Section>

                <Section title="TLS">
                    <ToggleRow
                        label="HTTPS"
                        hint="Serve over TLS and redirect HTTP to HTTPS."
                        checked={https}
                        onCheckedChange={setHttps}
                    />
                    {https && (
                        <Field
                            label="Certificate Type"
                            hint={
                                certType === 'none'
                                    ? 'Traefik picks an uploaded certificate that matches this host.'
                                    : certType === 'letsencrypt'
                                      ? 'A certificate is issued automatically for this host.'
                                      : undefined
                            }
                        >
                            <SearchSelect
                                aria-label="Certificate Type"
                                value={certType}
                                onValueChange={setCertType}
                                options={[
                                    {
                                        value: 'none',
                                        label: 'None',
                                        icon: <LockOpen className="size-4 shrink-0 text-muted-foreground" />,
                                    },
                                    {
                                        value: 'letsencrypt',
                                        label: "Let's Encrypt",
                                        icon: <ShieldCheck className="size-4 shrink-0 text-emerald-600" />,
                                    },
                                    {
                                        value: 'custom',
                                        label: 'Custom',
                                        icon: <KeyRound className="size-4 shrink-0 text-muted-foreground" />,
                                    },
                                ]}
                            />
                        </Field>
                    )}
                    {https && certType === 'custom' && (
                        <Field
                            label="Custom Cert Resolver"
                            hint="The resolver's name in your Traefik static configuration."
                        >
                            <input
                                aria-label="Custom Cert Resolver"
                                value={resolver}
                                onChange={(e) => setResolver(e.target.value)}
                                placeholder="myresolver"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </Field>
                    )}
                </Section>

                <Section title="Advanced">
                    <ToggleRow
                        label="Custom Entrypoint"
                        hint="By default web or websecure is used."
                        checked={useEntrypoint}
                        onCheckedChange={setUseEntrypoint}
                    />
                    {useEntrypoint && (
                        <Field label="Entrypoint Name" hint="Must exist in your Traefik static configuration.">
                            <input
                                aria-label="Entrypoint Name"
                                value={entrypoint}
                                onChange={(e) => setEntrypoint(e.target.value)}
                                placeholder="internal"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        </Field>
                    )}
                    <Field label="Middlewares" hint="References to middlewares defined in your Traefik configuration.">
                        <div className="flex items-center gap-1">
                            <input
                                aria-label="Middleware reference"
                                value={middleware}
                                onChange={(e) => setMiddleware(e.target.value)}
                                onKeyDown={(e) => {
                                    if (e.key !== 'Enter') return;
                                    e.preventDefault();
                                    addMiddleware();
                                }}
                                placeholder="rate-limit@file"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                            <IconButton label="Add middleware" onClick={addMiddleware} disabled={!middleware.trim()}>
                                <Plus className="size-4" />
                            </IconButton>
                        </div>
                        {middlewares.length > 0 && (
                            <ul className="flex flex-wrap gap-1.5">
                                {middlewares.map((name) => (
                                    <li
                                        key={name}
                                        className="flex items-center gap-1 rounded-md bg-foreground/[0.05] py-0.5 pr-0.5 pl-2 font-mono text-[11px]"
                                    >
                                        {name}
                                        <button
                                            type="button"
                                            aria-label={`Remove ${name}`}
                                            title={`Remove ${name}`}
                                            onClick={() => setMiddlewares(middlewares.filter((m) => m !== name))}
                                            className="cursor-pointer rounded p-0.5 text-muted-foreground hover:text-destructive"
                                        >
                                            <X className="size-3" />
                                        </button>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </Field>
                </Section>
            </div>
            <SheetFooter>
                <Button type="button" onClick={saveDomain} disabled={saving}>
                    {saving ? 'Saving…' : domain ? 'Save changes' : 'New Domain'}
                </Button>
            </SheetFooter>
        </>
    );
}
