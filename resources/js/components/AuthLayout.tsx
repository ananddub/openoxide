import type { ReactNode } from 'react';
import { Logo } from './Logo';

export function AuthLayout({ title, subtitle, children }: { title: string; subtitle: string; children: ReactNode }) {
    return (
        <div className="flex min-h-screen w-full bg-background text-foreground">
            {/* Left Showcase Panel — exact OpenOxide Geist design */}
            <div className="relative hidden flex-col justify-between overflow-hidden bg-[#171717] p-12 text-[#fafafa] select-none lg:flex lg:w-1/2">
                <div
                    aria-hidden
                    className="pointer-events-none absolute inset-0 opacity-70"
                    style={{
                        background: [
                            'radial-gradient(55% 60% at 18% 8%, rgba(0,124,240,0.38), transparent 70%)',
                            'radial-gradient(45% 50% at 82% 0%, rgba(0,223,216,0.30), transparent 70%)',
                            'radial-gradient(50% 55% at 88% 72%, rgba(255,0,128,0.26), transparent 70%)',
                            'radial-gradient(42% 45% at 12% 92%, rgba(249,203,40,0.18), transparent 70%)',
                        ].join(','),
                    }}
                />

                <div className="relative z-10 flex items-center gap-2.5">
                    <Logo className="size-8 text-white" />
                    <span className="text-lg font-semibold tracking-tight text-white">OpenOxide</span>
                </div>

                <div className="relative z-10 my-auto flex max-w-lg flex-col gap-6">
                    <h1 className="text-4xl leading-[1.15] font-semibold tracking-[-0.03em] text-white">
                        Deploy anything. Own everything.
                    </h1>
                    <p className="max-w-[55ch] text-sm leading-relaxed text-white/60">
                        OpenOxide is the self-hosted developer platform that puts you in full control. Build, deploy,
                        and manage your applications and Docker containers on your own servers over SSH.
                    </p>
                    <p className="text-sm leading-relaxed text-white/80">
                        The open source alternative to Netlify, Vercel, and Heroku.
                    </p>
                    <div className="mt-2 flex flex-wrap items-center gap-2">
                        {['Fast', 'Docker', 'SSH Native', 'Self hosted'].map((label) => (
                            <span
                                key={label}
                                className="rounded-full border border-white/15 bg-white/5 px-2.5 py-1 font-mono text-[11px] tracking-[0.08em] text-white/70 uppercase"
                            >
                                {label}
                            </span>
                        ))}
                    </div>
                </div>

                <div className="relative z-10 font-mono text-xs text-white/60">OpenOxide Control Plane</div>
            </div>

            {/* Right Form Panel */}
            <main className="relative flex flex-1 flex-col items-center justify-center bg-background px-4 py-12">
                <div className="mb-8 flex items-center gap-2 lg:hidden">
                    <Logo className="size-7 text-foreground" />
                    <span className="text-lg font-semibold tracking-tight">OpenOxide</span>
                </div>

                <div className="relative z-10 w-full max-w-md rounded-xl border bg-card p-8 shadow-[0_1px_1px_rgba(0,0,0,0.02),0_8px_16px_-4px_rgba(0,0,0,0.06),0_24px_32px_-8px_rgba(0,0,0,0.08)]">
                    <div className="mb-8 flex flex-col items-center gap-2">
                        <h2 className="text-2xl font-semibold tracking-[-0.02em] text-foreground">{title}</h2>
                        <p className="text-center text-sm text-muted-foreground">{subtitle}</p>
                    </div>
                    {children}
                </div>
            </main>
        </div>
    );
}
