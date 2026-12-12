import { useForm } from '@inertiajs/react';
import { Box, Check, ChevronRight, Database, Layers2 } from 'lucide-react';
import { type ComponentType, type CSSProperties, type FormEvent, type ReactNode, useState } from 'react';
import { defaultServerId } from '../../lib/servers';
import { cn } from '../../lib/utils';
import { LibsqlIcon, MariadbIcon, MongodbIcon, MysqlIcon, PostgresqlIcon, RedisIcon } from '../icons/BrandLogos';
import { FormErrors } from '../shared/FormErrors';
import { StepTimeline, WizardField } from '../shared/StepTimeline';
import { Button } from '../ui/button';
import { INPUT_SURFACE_CLS, Input } from '../ui/input';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { type EnvRow, EnvRowsCard, serializeEnv } from './EnvRowsCard';
import { ServerOptionIcon } from '../OsLogo';

type ServiceKind = 'app' | 'compose' | 'database';

type Named = { id: number; name: string };

const SIMPLE_KINDS = {
    app: {
        noun: 'application',
        description: 'Source and build settings are configured after creation.',
        placeholder: 'Frontend',
        icon: Box,
    },
    compose: {
        noun: 'compose stack',
        description: 'The compose file or repository is added after creation.',
        placeholder: 'Monitoring stack',
        icon: Layers2,
    },
};

const DB_KINDS: {
    id: string;
    label: string;
    image: string;
    port: number;
    accent: string;
    icon: ComponentType<{ className?: string }>;
}[] = [
    {
        id: 'postgres',
        label: 'PostgreSQL',
        image: 'postgres:17',
        port: 5432,
        accent: '#3b82f6',
        icon: PostgresqlIcon,
    },
    {
        id: 'mysql',
        label: 'MySQL',
        image: 'mysql:8',
        port: 3306,
        accent: '#0ea5e9',
        icon: MysqlIcon,
    },
    {
        id: 'mariadb',
        label: 'MariaDB',
        image: 'mariadb:11',
        port: 3306,
        accent: '#d97706',
        icon: MariadbIcon,
    },
    {
        id: 'mongodb',
        label: 'MongoDB',
        image: 'mongo:7',
        port: 27017,
        accent: '#10b981',
        icon: MongodbIcon,
    },
    {
        id: 'redis',
        label: 'Redis',
        image: 'redis:7',
        port: 6379,
        accent: '#ef4444',
        icon: RedisIcon,
    },
    {
        id: 'libsql',
        label: 'LibSQL',
        image: 'ghcr.io/turso-labs/libsql:latest',
        port: 8080,
        accent: '#14b8a6',
        icon: LibsqlIcon,
    },
];

export const RESOURCE_PRESETS = [
    { id: 'micro', label: 'Micro', cpu: '0.25', mem: '256m' },
    { id: 'small', label: 'Small', cpu: '0.5', mem: '512m' },
    { id: 'medium', label: 'Medium', cpu: '1', mem: '1024m' },
    { id: 'large', label: 'Large', cpu: '2', mem: '2048m' },
] as const;

const SIZES = [
    ...RESOURCE_PRESETS.map((p) => ({
        id: p.id,
        label: p.label,
        detail: `${p.cpu} vCPU · ${p.mem}`,
    })),
    { id: 'default', label: 'No limits', detail: 'Server default' },
    { id: 'custom', label: 'Custom', detail: 'Set your own' },
];

const MONO_CLS = 'font-mono';

export function Disclosure({ title, hint, children }: { title: string; hint: string; children: ReactNode }) {
    return (
        <details className="group rounded-lg border">
            <summary className="flex cursor-pointer list-none items-center gap-2 px-3 py-2.5 text-xs font-semibold text-foreground select-none [&::-webkit-details-marker]:hidden">
                <ChevronRight className="size-3.5 text-muted-foreground transition-transform group-open:rotate-90" />
                {title}
                <span className="ms-auto truncate font-normal text-muted-foreground">{hint}</span>
            </summary>
            <div className="flex flex-col gap-4 border-t p-3">{children}</div>
        </details>
    );
}

type Server = Named & {
    host: string;
    status: string;
    os_info?: string | null;
    is_local?: boolean | null;
};

type CreateProps = {
    open: boolean;
    project: { id: number; name: string };
    activeEnv: Named | null;
    servers: Server[];
    onClose: () => void;
};

export function CreateServiceSheet({
    kind,
    environments,
    vaultProviders,
    ...props
}: CreateProps & {
    kind: ServiceKind;
    environments: Named[];
    vaultProviders: Named[];
}) {
    return kind === 'database' ? (
        <CreateDatabaseSheet {...props} environments={environments} vaultProviders={vaultProviders} />
    ) : (
        <CreateSimpleSheet {...props} kind={kind} />
    );
}

function ServerSelect({
    servers,
    value,
    onValueChange,
}: {
    servers: Server[];
    value: string;
    onValueChange: (value: string) => void;
}) {
    return (
        <WizardField label="Server">
            <SearchSelect
                aria-label="Server"
                searchPlaceholder="Search by name or host…"
                value={value}
                onValueChange={onValueChange}
                placeholder="No servers yet. Add one before deploying."
                searchable
                options={servers.map((s) => ({
                    value: String(s.id),
                    label: s.name,
                    detail: `${s.host} · ${s.status}`,
                    icon: <ServerOptionIcon server={s} />,
                }))}
            />
        </WizardField>
    );
}

function CreateSimpleSheet({
    open,
    kind,
    project,
    activeEnv,
    servers,
    onClose,
}: CreateProps & { kind: keyof typeof SIMPLE_KINDS }) {
    const meta = SIMPLE_KINDS[kind];
    const form = useForm({
        server_id: defaultServerId(servers),
        name: '',
        description: '',
    });
    const { data, setData } = form;

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.transform((d) => ({
            ...d,
            kind,
            environment_id: activeEnv?.id ?? null,
            server_id: d.server_id ? Number(d.server_id) : null,
        }));
        form.post(`/projects/${project.id}/services`, { onSuccess: onClose });
    };

    return (
        <Sheet open={open} onOpenChange={(o) => !o && onClose()}>
            <SheetContent>
                <SheetHeader className="flex-row items-center gap-3 pe-14">
                    <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border bg-card">
                        <meta.icon className="size-5" />
                    </span>
                    <div className="flex min-w-0 flex-col gap-1">
                        <SheetTitle>New {meta.noun}</SheetTitle>
                        <SheetDescription>{meta.description}</SheetDescription>
                    </div>
                </SheetHeader>

                <form onSubmit={submit} className="flex min-h-0 flex-1 flex-col">
                    <div className="flex flex-1 flex-col gap-4 overflow-y-auto px-6 py-5">
                        <WizardField label="Name" htmlFor="service-name" required>
                            <Input
                                id="service-name"
                                autoFocus
                                required
                                maxLength={120}
                                placeholder={meta.placeholder}
                                value={data.name}
                                onChange={(e) => setData('name', e.target.value)}
                            />
                        </WizardField>
                        <ServerSelect
                            servers={servers}
                            value={data.server_id}
                            onValueChange={(v) => setData('server_id', v)}
                        />
                        <WizardField label="Description" htmlFor="service-description" optional>
                            <textarea
                                id="service-description"
                                rows={3}
                                placeholder="What is this service for?"
                                value={data.description}
                                onChange={(e) => setData('description', e.target.value)}
                                className={cn(INPUT_SURFACE_CLS, 'h-auto')}
                            />
                        </WizardField>
                    </div>

                    <FormErrors errors={form.errors} />

                    <SheetFooter className="justify-between">
                        <span className="truncate text-xs text-muted-foreground">
                            {activeEnv && `In ${activeEnv.name}`}
                        </span>
                        <Button
                            type="submit"
                            disabled={!data.name.trim() || form.processing}
                            className="ml-auto min-w-32"
                        >
                            {form.processing ? 'Creating…' : `Create ${meta.noun}`}
                        </Button>
                    </SheetFooter>
                </form>
            </SheetContent>
        </Sheet>
    );
}

function CreateDatabaseSheet({
    open,
    project,
    activeEnv,
    environments,
    servers,
    vaultProviders,
    onClose,
}: CreateProps & { environments: Named[]; vaultProviders: Named[] }) {
    const [stepIdx, setStepIdx] = useState(0);
    const [reached, setReached] = useState(0);
    const [plan, setPlan] = useState('small');
    const [customCpu, setCustomCpu] = useState('');
    const [customMem, setCustomMem] = useState('');
    const [envRows, setEnvRows] = useState<EnvRow[]>([]);
    const [nameEdited, setNameEdited] = useState(false);

    const form = useForm({
        environment_id: String(activeEnv?.id ?? environments[0]?.id ?? ''),
        server_id: defaultServerId(servers),
        name: '',
        description: '',
        db_kind: '',
        db_name: 'app_db',
        db_user: 'admin',
        db_password: '',
        image: '',
        port: '',
        env_vars: '',
    });
    const { data, setData } = form;

    const engine = DB_KINDS.find((k) => k.id === data.db_kind);
    const defaultPort = engine?.port ?? 5432;
    const server = servers.find((s) => String(s.id) === data.server_id);
    const size = SIZES.find((s) => s.id === plan);
    const last = stepIdx === 2;

    const canContinue =
        stepIdx === 0
            ? !!engine
            : stepIdx === 1
              ? plan !== 'custom' || !!(customCpu.trim() || customMem.trim())
              : !!data.name.trim();

    const goTo = (index: number) => {
        setStepIdx(index);
        setReached((r) => Math.max(r, index));
    };

    const pickEngine = (k: (typeof DB_KINDS)[number]) => {
        setData((d) => ({
            ...d,
            db_kind: k.id,
            image: k.image,
            name: nameEdited ? d.name : `${k.id}-db`,
        }));
        goTo(1);
    };

    const updateEnvRows = (updater: (prev: EnvRow[]) => EnvRow[]) => {
        setEnvRows((prev) => {
            const next = updater(prev);
            setData('env_vars', serializeEnv(next));
            return next;
        });
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        if (!canContinue) return;
        if (!last) {
            goTo(stepIdx + 1);
            return;
        }

        const preset = RESOURCE_PRESETS.find((p) => p.id === plan);
        const custom = plan === 'custom';
        form.transform((d) => ({
            ...d,
            kind: 'database',
            environment_id: d.environment_id ? Number(d.environment_id) : null,
            server_id: d.server_id ? Number(d.server_id) : null,
            port: d.port.trim() ? Number(d.port) : defaultPort,
            cpu_limit: preset?.cpu ?? (custom ? customCpu.trim() : ''),
            memory_limit: preset?.mem ?? (custom ? customMem.trim() : ''),
        }));
        form.post(`/projects/${project.id}/services`, {
            preserveScroll: true,
            onSuccess: onClose,
        });
    };

    const steps = [
        { id: 'source', label: 'Engine', summary: engine?.label },
        {
            id: 'runtime',
            label: 'Server and size',
            summary: `${server?.name ?? 'No server'} · ${size?.label}`,
        },
        { id: 'details', label: 'Name and settings', summary: data.name },
    ];

    return (
        <Sheet open={open} onOpenChange={(o) => !o && onClose()}>
            <SheetContent>
                <SheetHeader className="flex-row items-center gap-3 pe-14">
                    <span className="flex size-10 shrink-0 items-center justify-center rounded-lg border bg-card">
                        <Database className="size-5" />
                    </span>
                    <div className="flex min-w-0 flex-col gap-1">
                        <SheetTitle>New database</SheetTitle>
                        <SheetDescription>Run a managed database container.</SheetDescription>
                    </div>
                </SheetHeader>

                <form onSubmit={submit} className="flex min-h-0 flex-1 flex-col">
                    <div className="flex-1 overflow-y-auto px-6 py-5">
                        <StepTimeline steps={steps} idx={stepIdx} reached={reached} onJump={setStepIdx}>
                            {stepIdx === 0 && (
                                <div className="grid grid-cols-3 gap-2.5">
                                    {DB_KINDS.map((k) => {
                                        const selected = data.db_kind === k.id;
                                        return (
                                            <button
                                                key={k.id}
                                                type="button"
                                                title={k.label}
                                                aria-label={k.label}
                                                aria-pressed={selected}
                                                onClick={() => pickEngine(k)}
                                                style={{ '--accent': k.accent } as CSSProperties}
                                                className={cn(
                                                    'group relative flex h-24 cursor-pointer items-center justify-center overflow-hidden rounded-xl border bg-card transition-all duration-200 outline-none focus-visible:ring-2 focus-visible:ring-ring active:scale-[0.97]',
                                                    selected
                                                        ? 'border-[color:var(--accent)] shadow-[0_0_0_1px_var(--accent),0_6px_20px_-8px_var(--accent)]'
                                                        : 'hover:-translate-y-0.5 hover:border-[color:color-mix(in_srgb,var(--accent)_45%,transparent)]',
                                                )}
                                            >
                                                <span
                                                    aria-hidden
                                                    className={cn(
                                                        'pointer-events-none absolute inset-0 bg-[radial-gradient(circle_at_50%_40%,color-mix(in_srgb,var(--accent)_22%,transparent),transparent_70%)] transition-opacity duration-200',
                                                        selected ? 'opacity-100' : 'opacity-0 group-hover:opacity-100',
                                                    )}
                                                />
                                                <k.icon className="relative size-11 transition-transform duration-200 group-hover:scale-110" />
                                                {selected && (
                                                    <span
                                                        aria-hidden
                                                        className="absolute end-1.5 top-1.5 flex size-4 items-center justify-center rounded-full bg-[color:var(--accent)] text-white"
                                                    >
                                                        <Check className="size-2.5" strokeWidth={3} />
                                                    </span>
                                                )}
                                            </button>
                                        );
                                    })}
                                </div>
                            )}

                            {stepIdx === 1 && (
                                <div className="flex flex-col gap-5">
                                    <ServerSelect
                                        servers={servers}
                                        value={data.server_id}
                                        onValueChange={(v) => setData('server_id', v)}
                                    />

                                    <WizardField label="Size" hint="You can change this later in service settings.">
                                        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3">
                                            {SIZES.map((s) => (
                                                <button
                                                    key={s.id}
                                                    type="button"
                                                    aria-pressed={plan === s.id}
                                                    onClick={() => setPlan(s.id)}
                                                    className={cn(
                                                        'cursor-pointer rounded-lg border bg-card px-3 py-2 text-start transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring/50',
                                                        plan === s.id
                                                            ? 'border-foreground/70 ring-1 ring-foreground/70'
                                                            : 'hover:border-foreground/25 hover:bg-muted/30',
                                                    )}
                                                >
                                                    <span className="block text-[13px] font-medium text-foreground">
                                                        {s.label}
                                                    </span>
                                                    <span className="block text-[11px] text-muted-foreground tabular-nums">
                                                        {s.detail}
                                                    </span>
                                                </button>
                                            ))}
                                        </div>
                                    </WizardField>

                                    {plan === 'custom' && (
                                        <div className="grid grid-cols-2 gap-3">
                                            <WizardField label="vCPU">
                                                <Input
                                                    autoFocus
                                                    placeholder="0.5"
                                                    value={customCpu}
                                                    onChange={(e) => setCustomCpu(e.target.value)}
                                                />
                                            </WizardField>
                                            <WizardField label="Memory">
                                                <Input
                                                    placeholder="512m"
                                                    value={customMem}
                                                    onChange={(e) => setCustomMem(e.target.value)}
                                                />
                                            </WizardField>
                                        </div>
                                    )}
                                </div>
                            )}

                            {last && (
                                <div className="flex flex-col gap-4">
                                    <WizardField label="Name" required>
                                        <Input
                                            autoFocus
                                            required
                                            maxLength={120}
                                            placeholder="my-database"
                                            value={data.name}
                                            onChange={(e) => {
                                                setNameEdited(true);
                                                setData('name', e.target.value);
                                            }}
                                        />
                                    </WizardField>

                                    {data.db_kind !== 'redis' && data.db_kind !== 'libsql' && (
                                        <div className="grid grid-cols-2 gap-3">
                                            <WizardField label="Database name">
                                                <Input
                                                    value={data.db_name}
                                                    onChange={(e) => setData('db_name', e.target.value)}
                                                />
                                            </WizardField>
                                            <WizardField label="Database user">
                                                <Input
                                                    value={data.db_user}
                                                    onChange={(e) => setData('db_user', e.target.value)}
                                                />
                                            </WizardField>
                                        </div>
                                    )}
                                    {data.db_kind !== 'libsql' && (
                                        <WizardField label="Password">
                                            <Input
                                                type="password"
                                                autoComplete="new-password"
                                                placeholder={
                                                    data.db_kind === 'redis' || data.db_kind === 'mongodb'
                                                        ? undefined
                                                        : 'Leave blank to generate one'
                                                }
                                                value={data.db_password}
                                                onChange={(e) => setData('db_password', e.target.value)}
                                            />
                                        </WizardField>
                                    )}
                                    <div className="grid grid-cols-[1fr_7rem] gap-3">
                                        <WizardField label="Docker image">
                                            <Input
                                                value={data.image}
                                                onChange={(e) => setData('image', e.target.value)}
                                                className={MONO_CLS}
                                            />
                                        </WizardField>
                                        <WizardField label="Port">
                                            <Input
                                                type="number"
                                                placeholder={String(defaultPort)}
                                                value={data.port}
                                                onChange={(e) => setData('port', e.target.value)}
                                            />
                                        </WizardField>
                                    </div>

                                    <Disclosure
                                        title="Environment variables"
                                        hint={envRows.length ? `${envRows.length} added` : 'None'}
                                    >
                                        <EnvRowsCard
                                            flat
                                            rows={envRows}
                                            onRowsChange={updateEnvRows}
                                            fileName={`${data.name.trim() || 'database'}.env`}
                                        />
                                        {vaultProviders.length > 0 && (
                                            <p className="text-xs text-muted-foreground">
                                                Vault secrets syntax supported: KEY=vault://secret/path
                                            </p>
                                        )}
                                    </Disclosure>

                                    <Disclosure title="Description" hint={data.description || 'Optional'}>
                                        <textarea
                                            rows={2}
                                            aria-label="Description"
                                            placeholder="What is this service for?"
                                            value={data.description}
                                            onChange={(e) => setData('description', e.target.value)}
                                            className={cn(INPUT_SURFACE_CLS, 'h-auto')}
                                        />
                                    </Disclosure>
                                </div>
                            )}
                        </StepTimeline>
                    </div>

                    <FormErrors errors={form.errors} />

                    <SheetFooter className="justify-between">
                        <span />
                        <Button type="submit" disabled={!canContinue || form.processing} className="min-w-32">
                            {!last ? 'Continue' : form.processing ? 'Creating…' : 'Create database'}
                        </Button>
                    </SheetFooter>
                </form>
            </SheetContent>
        </Sheet>
    );
}
