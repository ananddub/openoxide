import { Head, Link, useForm, usePage } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { AuthField, AuthInput, SubmitButton } from '../../components/AuthFields';
import { AuthLayout } from '../../components/AuthLayout';

export default function ForgotPassword({ mail_configured }: { mail_configured: boolean }) {
    const { status } = usePage<{ status?: string | null }>().props;
    const { data, setData, post, processing, errors } = useForm({ email: '' });

    const submit = (e: FormEvent) => {
        e.preventDefault();
        post('/forgot-password');
    };

    return (
        <>
            <Head title="Forgot password" />
            <AuthLayout title="Forgot password" subtitle="We'll email you a link to choose a new one.">
                <form onSubmit={submit} className="space-y-3.5">
                    {!mail_configured && (
                        <p role="note" className="text-xs leading-5 text-muted-foreground">
                            This panel has no mail provider set up. Ask the administrator to run{' '}
                            <code className="font-mono text-foreground">
                                laravel user:reset-password --email &lt;address&gt;
                            </code>{' '}
                            on the server.
                        </p>
                    )}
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
                    <SubmitButton processing={processing} idle="Send reset link" busy="Sending..." />
                    <Link
                        href="/login"
                        className="block text-center text-xs text-muted-foreground hover:text-foreground"
                    >
                        Back to sign in
                    </Link>
                </form>
            </AuthLayout>
        </>
    );
}
