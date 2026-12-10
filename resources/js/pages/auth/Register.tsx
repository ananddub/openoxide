import { Head, Link, useForm } from '@inertiajs/react';
import { ArrowRight, Loader2, Lock, Mail, User } from 'lucide-react';
import type { FormEvent } from 'react';
import { AuthLayout } from '../../components/AuthLayout';

export default function Register() {
    const { data, setData, post, processing, errors } = useForm({
        name: '',
        email: '',
        password: '',
        password_confirmation: '',
    });

    const submit = (e: FormEvent) => {
        e.preventDefault();
        post('/register');
    };

    return (
        <>
            <Head title="Create account" />
            <AuthLayout title="Create an account" subtitle="Start deploying on your own servers in minutes">
                <form onSubmit={submit} className="space-y-4">
                    <div>
                        <label htmlFor="name" className="mb-1.5 block text-[13px] font-medium text-foreground">
                            Name
                        </label>
                        <div className="relative">
                            <User className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
                            <input
                                id="name"
                                type="text"
                                autoComplete="name"
                                value={data.name}
                                onChange={(e) => setData('name', e.target.value)}
                                placeholder="Alex Rivera"
                                className="h-9 w-full rounded-md border border-input bg-card pr-3 pl-9 text-sm text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                                required
                                autoFocus
                            />
                        </div>
                        {errors.name && <p className="mt-1.5 text-xs text-danger">{errors.name}</p>}
                    </div>

                    <div>
                        <label htmlFor="email" className="mb-1.5 block text-[13px] font-medium text-foreground">
                            Email address
                        </label>
                        <div className="relative">
                            <Mail className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
                            <input
                                id="email"
                                type="email"
                                autoComplete="email"
                                value={data.email}
                                onChange={(e) => setData('email', e.target.value)}
                                placeholder="you@example.com"
                                className="h-9 w-full rounded-md border border-input bg-card pr-3 pl-9 text-sm text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                                required
                            />
                        </div>
                        {errors.email && <p className="mt-1.5 text-xs text-danger">{errors.email}</p>}
                    </div>

                    <div>
                        <label htmlFor="password" className="mb-1.5 block text-[13px] font-medium text-foreground">
                            Password
                        </label>
                        <div className="relative">
                            <Lock className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
                            <input
                                id="password"
                                type="password"
                                autoComplete="new-password"
                                value={data.password}
                                onChange={(e) => setData('password', e.target.value)}
                                placeholder="••••••••"
                                className="h-9 w-full rounded-md border border-input bg-card pr-3 pl-9 text-sm text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                                required
                            />
                        </div>
                        {errors.password && <p className="mt-1.5 text-xs text-danger">{errors.password}</p>}
                    </div>

                    <div>
                        <label
                            htmlFor="password_confirmation"
                            className="mb-1.5 block text-[13px] font-medium text-foreground"
                        >
                            Confirm password
                        </label>
                        <div className="relative">
                            <Lock className="pointer-events-none absolute top-1/2 left-3 size-4 -translate-y-1/2 text-muted-foreground" />
                            <input
                                id="password_confirmation"
                                type="password"
                                autoComplete="new-password"
                                value={data.password_confirmation}
                                onChange={(e) => setData('password_confirmation', e.target.value)}
                                placeholder="••••••••"
                                className="h-9 w-full rounded-md border border-input bg-card pr-3 pl-9 text-sm text-foreground placeholder:text-muted-foreground focus:border-ring focus:outline-none"
                                required
                            />
                        </div>
                    </div>

                    <button
                        type="submit"
                        disabled={processing}
                        className="flex h-9 w-full items-center justify-center gap-2 rounded-md bg-primary px-4 text-sm font-medium text-primary-foreground transition-opacity hover:opacity-90 disabled:opacity-50"
                    >
                        {processing ? (
                            <>
                                <Loader2 className="size-4 animate-spin" />
                                Creating account...
                            </>
                        ) : (
                            <>
                                Create account
                                <ArrowRight className="size-4" />
                            </>
                        )}
                    </button>
                </form>

                <p className="mt-6 text-center text-xs text-muted-foreground">
                    Already have an account?{' '}
                    <Link href="/login" className="font-medium text-foreground underline-offset-4 hover:underline">
                        Sign in
                    </Link>
                </p>
            </AuthLayout>
        </>
    );
}
