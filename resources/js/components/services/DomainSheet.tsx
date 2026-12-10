import { router } from '@inertiajs/react';
import { Trash2, Wand2 } from 'lucide-react';
import { useMemo, useState } from 'react';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { parseComposeServiceNames, pastedCompose } from '../shared/compose';
import { Button } from '../ui/button';
import { Checkbox } from '../ui/checkbox';
import { SearchSelect } from '../ui/search-select';
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from '../ui/select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { INPUT_CLS, type ServerItem, type ServiceDetail, type ServiceDomainItem } from './types';

const CUSTOM = '__custom__';

/** sslip.io resolves a name to the IP written inside it, so only a public IPv4 host works. */
function publicIpv4(host: string | undefined): string | null {
    const parts = host?.trim().split('.') ?? [];
    const valid = parts.length === 4 && parts.every((p) => /^\d{1,3}$/.test(p) && Number(p) <= 255);
    return valid && parts[0] !== '127' && parts[0] !== '0' ? parts.join('.') : null;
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
    const [https, setHttps] = useState(domain?.https ?? true);
    const [certType, setCertType] = useState(domain?.certificate_type || 'letsencrypt');
    const [stripPath, setStripPath] = useState(domain?.strip_path ?? false);
    const [serviceName, setServiceName] = useState(initialService);
    const [saving, setSaving] = useState(false);
    const [customService, setCustomService] = useState(
        () => !!domain?.service_name && !composeServices.some((s) => s.name === domain.service_name),
    );
    const [customPort, setCustomPort] = useState(false);

    const composeService = composeServices.find((s) => s.name === serviceName);
    const ports = composeService?.containerPorts ?? [];
    const pickService = !customService && composeServices.length > 0;
    const pickPort = !customPort && ports.includes(Number(port));
    const serverIp = publicIpv4(servers.find((s) => s.id === service.server_id)?.host);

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
                <SheetTitle>{domain ? 'Edit Domain' : 'Add Domain'}</SheetTitle>
                <SheetDescription>Configure hostname, path routing and TLS termination.</SheetDescription>
            </SheetHeader>
            <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                <div className="flex flex-col gap-1.5">
                    <span className="text-xs font-medium text-foreground">Host</span>
                    <input
                        aria-label="Host"
                        value={host}
                        onChange={(e) => setHost(e.target.value)}
                        placeholder="app.example.com"
                        className={cn(INPUT_CLS, 'font-mono')}
                    />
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
                            Needs a server whose host is a public IPv4 address.
                        </span>
                    )}
                </div>
                {service.kind === 'compose' && (
                    <div className="flex flex-col gap-1.5">
                        <span className="text-xs font-medium text-foreground">Compose Service Name</span>
                        {pickService ? (
                            <SearchSelect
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
                                    })),
                                    { value: CUSTOM, label: 'Custom name…' },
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
                                aria-label="Container port"
                                searchPlaceholder="Search ports…"
                                value={port}
                                onValueChange={(v) => (v === CUSTOM ? setCustomPort(true) : setPort(v))}
                                options={[
                                    ...ports.map((p) => ({ value: String(p), label: String(p) })),
                                    { value: CUSTOM, label: 'Custom port…' },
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
                    <Select value={certType} onValueChange={(v) => v && setCertType(v)}>
                        <SelectTrigger className="h-9 bg-background">
                            <SelectValue>
                                {certType === 'letsencrypt'
                                    ? "Let's Encrypt"
                                    : certType === 'custom'
                                      ? 'Custom resolver'
                                      : 'None'}
                            </SelectValue>
                        </SelectTrigger>
                        <SelectContent>
                            <SelectItem value="letsencrypt">Let's Encrypt</SelectItem>
                            <SelectItem value="custom">Custom resolver</SelectItem>
                            <SelectItem value="none">None</SelectItem>
                        </SelectContent>
                    </Select>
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
            <SheetFooter className="justify-between">
                <div>
                    {domain && (
                        <Button
                            type="button"
                            variant="ghost"
                            onClick={() => deleteDomain(domain.id, onClose)}
                            className="h-8 gap-1.5 text-xs text-destructive hover:text-destructive"
                        >
                            <Trash2 className="size-3.5" /> Delete
                        </Button>
                    )}
                </div>
                <Button type="button" onClick={saveDomain} disabled={saving} className="h-8 px-4 text-xs">
                    {saving ? 'Saving…' : domain ? 'Save changes' : 'Add Domain'}
                </Button>
            </SheetFooter>
        </>
    );
}
