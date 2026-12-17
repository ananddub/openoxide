import { Head, Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { AuthField, AuthInput, PasswordField, SubmitButton } from '../../components/AuthFields';
import { AuthLayout } from '../../components/AuthLayout';
import { Checkbox } from '../../components/ui/checkbox';

export default function Login() {
    const { status } = usePage<{ status?: string | null }>().props;
    const { data, setData, post, processing, errors } = useForm({
        email: '',
        password: '',
        remember: false,
    });

    const submit = (e: FormEvent) => {
        e.preventDefault();
        post('/login');
    };

    return (
        <>
            <Head title="Sign in" />
            <AuthLayout title="Sign in" subtitle="Welcome back.">
                <form onSubmit={submit} className="space-y-3.5">
                    {status && (
                        <p role="status" className="text-xs leading-5 text-foreground">
                            {status}
                        </p>
                    )}
                    <AuthField id="email" label="Email address" error={errors.email}>
                        <AuthInput
                            id="email"
                            type="email"
                            autoComplete="username"
                            value={data.email}
                            onChange={(e) => setData('email', e.target.value)}
                            placeholder="you@example.com"
                            error={errors.email}
                            required
                            autoFocus
                        />
                    </AuthField>

                    <PasswordField
                        id="password"
                        label="Password"
                        autoComplete="current-password"
                        value={data.password}
                        onChange={(e) => setData('password', e.target.value)}
                        placeholder="••••••••"
                        error={errors.password}
                        required
                    />

                    <div className="flex items-center justify-between">
                        <label
                            onClick={() => setData('remember', !data.remember)}
                            className="flex cursor-pointer items-center gap-2.5 text-xs text-muted-foreground select-none"
                        >
                            <Checkbox checked={data.remember} onCheckedChange={(v) => setData('remember', v)} />
                            Keep me signed in
                        </label>
                        <Link href="/forgot-password" className="text-xs text-muted-foreground hover:text-foreground">
                            Forgot password?
                        </Link>
                    </div>

                    <SubmitButton processing={processing} idle="Sign in" busy="Signing in..." />
                </form>
            </AuthLayout>
        </>
    );
}
