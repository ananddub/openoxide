import { router } from '@inertiajs/react';
import {
    CheckCircle2,
    KeyRound,
    Loader2,
    LockOpen,
    Pencil,
    Plug,
    ShieldCheck,
    TriangleAlert,
    Wand2,
} from 'lucide-react';
import { useMemo, useState } from 'react';
import { csrfToken } from '../../lib/csrfToken';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import { ServiceIcon } from '../shared/ServiceIcon';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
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
}: Omit<DomainFormProps, 'onClose'> & { open: boolean; onOpenChange: (open: boolean) => void }) {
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
                body: JSON.stringify({ host: host.trim(), server_id: service.server_id }),
            });
            if (!response.ok) {
                const body = await response.json().catch(() => null);
                const error = body?.errors?.host?.[0] ?? body?.message ?? 'Could not validate the domain.';
                setValidation({ valid: false, resolved_ips: [], expected_ip: null, message: String(error) });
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
        setSaving(true);
        const payload = {
            host: host.trim(),
            path: path.trim() || '/',
            port: Number(port) || 3000,
            https,
            certificate_type: certType,
            strip_path: stripPath,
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
            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Host</span>
                    <div className="flex gap-2">
                        <input
                            aria-label="Host"
                            value={host}
                            onChange={(e) => {
                                setHost(e.target.value);
                                setValidation(null);
                            }}
                            placeholder="app.example.com"
                            className={cn(INPUT_CLS, 'flex-1 font-mono')}
                        />
                        <Button
                            type="button"
                            variant="outline"
                            onClick={validateHost}
                            disabled={!host.trim() || validating}
                            className="h-9 gap-1.5 text-xs"
                        >
                            {validating ? (
                                <Loader2 className="size-3.5 animate-spin" />
                            ) : (
                                <ShieldCheck className="size-3.5" />
                            )}
                            Validate
                        </Button>
                    </div>
                    {validation && (
                        <div
                            role="status"
                            className={cn(
                                'flex items-start gap-2 rounded-md border px-3 py-2 text-xs',
                                validation.valid
                                    ? 'border-emerald-500/30 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400'
                                    : 'border-amber-500/30 bg-amber-500/10 text-amber-600 dark:text-amber-400',
                            )}
                        >
                            {validation.valid ? (
                                <CheckCircle2 className="mt-0.5 size-3.5 shrink-0" />
                            ) : (
                                <TriangleAlert className="mt-0.5 size-3.5 shrink-0" />
                            )}
                            <span>{validation.message}</span>
                        </div>
                    )}
                    <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        onClick={generateHost}
                        disabled={!serverIp}
                        className="gap-1.5 self-start text-xs"
                    >
                        <Wand2 className="size-3.5" /> Generate sslip.io domain
                    </Button>
                    {!serverIp && (
                        <span className="text-[11px] text-muted-foreground">
                            Needs a server with a public IPv4 address (set OPENOXIDE_PUBLIC_IP for the local host).
                        </span>
                    )}
                </div>
                {service.kind === 'compose' && (
                    <div className="flex flex-col gap-1.5">
                        <span className="text-xs font-medium text-foreground">Compose Service Name</span>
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
                                                service={{ kind: 'compose', name: s.name, image: s.image }}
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
                            <input
                                aria-label="Compose service name"
                                value={serviceName}
                                onChange={(e) => setServiceName(e.target.value)}
                                placeholder="web"
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        )}
                    </div>
                )}
                <div className="grid grid-cols-2 gap-3">
                    <label className="flex flex-col gap-1.5">
                        <span className="text-xs font-medium text-foreground">Path</span>
                        <input
                            value={path}
                            onChange={(e) => setPath(e.target.value)}
                            placeholder="/"
                            className={cn(INPUT_CLS, 'font-mono')}
                        />
                    </label>
                    <div className="flex flex-col gap-1.5">
                        <span className="text-xs font-medium text-foreground">Container Port</span>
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
                                value={port}
                                onChange={(e) => {
                                    setCustomPort(true);
                                    setPort(e.target.value);
                                }}
                                className={cn(INPUT_CLS, 'font-mono')}
                            />
                        )}
                    </div>
                </div>
                <label className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">TLS Certificate</span>
                    <SearchSelect
                        aria-label="TLS Certificate"
                        value={certType}
                        onValueChange={setCertType}
                        options={[
                            {
                                value: 'letsencrypt',
                                label: "Let's Encrypt",
                                icon: <ShieldCheck className="size-4 shrink-0 text-emerald-600" />,
                            },
                            {
                                value: 'custom',
                                label: 'Custom resolver',
                                icon: <KeyRound className="size-4 shrink-0 text-muted-foreground" />,
                            },
                            {
                                value: 'none',
                                label: 'None',
                                icon: <LockOpen className="size-4 shrink-0 text-muted-foreground" />,
                            },
                        ]}
                    />
                </label>
                <div className="flex flex-col gap-2.5 pt-1">
                    <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                        <Checkbox checked={https} onCheckedChange={(c) => setHttps(Boolean(c))} />
                        Enable HTTPS
                    </label>
                    <label className="flex cursor-pointer items-center gap-2 text-xs font-medium text-foreground">
                        <Checkbox checked={stripPath} onCheckedChange={(c) => setStripPath(Boolean(c))} />
                        Strip path prefix before forwarding
                    </label>
                </div>
            </div>
            <SheetFooter>
                <Button type="button" onClick={saveDomain} disabled={saving}>
                    {saving ? 'Saving…' : domain ? 'Save changes' : 'New Domain'}
                </Button>
            </SheetFooter>
        </>
    );
}
