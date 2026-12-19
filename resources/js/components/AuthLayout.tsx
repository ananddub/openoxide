import type { ReactNode } from 'react';
import { cn } from '../lib/utils';
import { Logo } from './Logo';
import { ModeToggle } from './ThemeMenu';

function Heading({ title, subtitle, className }: { title: string; subtitle: string; className?: string }) {
    return (
        <div className={cn('flex flex-col gap-1.5', className)}>
            <h1 className="text-xl font-semibold tracking-[-0.02em] text-foreground">{title}</h1>
            <p className="text-[13px] text-muted-foreground">{subtitle}</p>
        </div>
    );
}

function Wordmark({ className }: { className?: string }) {
    return (
        <div className={cn('flex items-center gap-2', className)}>
            <Logo className="size-5 text-foreground" />
            <span className="text-[15px] font-semibold tracking-tight">OpenOxide</span>
        </div>
    );
}

const LOG: { time: string; text: string; tone?: 'ok' | 'dim' }[] = [
    { time: '14:02:11', text: 'ssh  connect edge-01.prod:22', tone: 'dim' },
    { time: '14:02:12', text: 'git  pull main · a41f9c2', tone: 'dim' },
    { time: '14:02:19', text: 'docker build web:a41f9c2' },
    { time: '14:02:41', text: 'docker run web:a41f9c2 → :3000' },
    { time: '14:02:43', text: 'proxy  route app.example.com ✓', tone: 'ok' },
    { time: '14:02:44', text: 'deploy live', tone: 'ok' },
];

function DeployPreview() {
    return (
        <div className="w-full max-w-[440px] overflow-hidden rounded-lg border border-border bg-card shadow-[0_1px_1px_rgb(0_0_0/0.03),0_12px_28px_-12px_rgb(0_0_0/0.18)]">
            <div className="flex items-center justify-between border-b border-border px-3.5 py-2.5">
                <span className="flex items-center gap-2 text-xs font-medium">
                    <span className="size-1.5 rounded-full bg-success-solid" />
                    web · production
                </span>
                <span className="font-mono text-[11px] text-muted-foreground">edge-01</span>
            </div>
            <ol className="flex flex-col gap-1.5 px-3.5 py-3 font-mono text-[11.5px] leading-5">
                {LOG.map((line) => (
                    <li key={line.time} className="flex gap-3">
                        <span className="text-muted-foreground/60">{line.time}</span>
                        <span
                            className={cn(
                                line.tone === 'ok' && 'text-success',
                                line.tone === 'dim' && 'text-muted-foreground',
                            )}
                        >
                            {line.text}
                        </span>
                    </li>
                ))}
            </ol>
        </div>
    );
}

const STATS = [
    { value: '5.8 MB', label: 'static Rust agent' },
    { value: 'mTLS', label: 'gRPC transport' },
    { value: 'Traefik', label: 'managed proxy' },
    { value: '100%', label: 'self-hosted' },
];

function PolishedPreview() {
    return (
        <div className="relative w-full max-w-[440px]">
            <div
                aria-hidden
                className="absolute inset-x-6 -bottom-2.5 h-full rounded-lg border border-border bg-card/50"
            />
            <div
                aria-hidden
                className="absolute inset-x-3 -bottom-1 h-full rounded-lg border border-border bg-card/70"
            />
            <div className="relative">
                <DeployPreview />
                <div className="absolute inset-x-0 bottom-0 h-0.5 overflow-hidden rounded-b-lg bg-border">
                    <div className="h-full w-full origin-left animate-[auth-progress_6s_ease-out_infinite] bg-success-solid" />
                </div>
            </div>
        </div>
    );
}

function PolishedAside() {
    return (
        <aside className="relative hidden flex-col items-center justify-center gap-10 overflow-hidden border-r border-border bg-muted/40 p-12 lg:flex">
            <div
                aria-hidden
                className="pointer-events-none absolute inset-0 [background-image:radial-gradient(60%_50%_at_50%_0%,color-mix(in_oklch,var(--primary)_7%,transparent),transparent)]"
            />
            <div
                aria-hidden
                className="pointer-events-none absolute inset-0 opacity-[0.55] [background-image:radial-gradient(var(--border)_1px,transparent_1px)] [background-size:20px_20px] [mask-image:radial-gradient(70%_70%_at_50%_50%,#000,transparent)]"
            />
            <PolishedPreview />
            <div className="relative w-full max-w-[440px] space-y-5">
                <div className="space-y-1.5">
                    <p className="text-lg font-semibold tracking-[-0.02em] text-foreground">
                        Deploy anything. Own everything.
                    </p>
                    <p className="text-[13px] leading-relaxed text-muted-foreground">
                        Build, ship and monitor apps and containers on your own servers. Connect over SSH and start
                        deploying.
                    </p>
                </div>
                <dl className="grid grid-cols-4 divide-x divide-border border-y border-border py-3">
                    {STATS.map((stat) => (
                        <div key={stat.label} className="px-4 first:pl-0">
                            <dt className="font-mono text-base font-semibold text-foreground">{stat.value}</dt>
                            <dd className="text-[11px] text-muted-foreground">{stat.label}</dd>
                        </div>
                    ))}
                </dl>
            </div>
        </aside>
    );
}

function FormSide({ title, subtitle, children }: { title: string; subtitle: string; children: ReactNode }) {
    return (
        <main
            className={cn(
                'relative flex flex-col overflow-hidden bg-[radial-gradient(60%_45%_at_50%_100%,color-mix(in_oklch,var(--primary)_5%,transparent),transparent)] px-6 py-8 sm:px-12 [&_button[type=submit]]:h-10 [&_input]:h-10',
            )}
        >
            <div className="relative flex items-center justify-between">
                <Wordmark />
                <ModeToggle />
            </div>
            <div className="relative mx-auto flex w-full max-w-[420px] flex-1 flex-col justify-center py-10">
                <div className="flex flex-col gap-8">
                    <Heading title={title} subtitle={subtitle} className="items-center text-center" />
                    {children}
                </div>
            </div>
            <p className="relative flex items-center justify-center gap-2 pb-10 font-mono text-[11px] text-muted-foreground lg:pb-0">
                <span className="size-1.5 rounded-full bg-success-solid" />
                Self-hosted · SSH-native · Docker
            </p>
        </main>
    );
}

export function AuthLayout({ title, subtitle, children }: { title: string; subtitle: string; children: ReactNode }) {
    return (
        <div className="grid min-h-screen w-full bg-background text-foreground lg:grid-cols-2">
            <PolishedAside />
            <FormSide title={title} subtitle={subtitle}>
                {children}
            </FormSide>
        </div>
    );
}
