import { Head, Link, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { AuthField, AuthInput, PasswordField, SubmitButton } from '../../components/AuthFields';
import { AuthLayout } from '../../components/AuthLayout';

export default function ResetPassword({ token, email, valid }: { token: string; email: string; valid: boolean }) {
    const { data, setData, post, processing, errors } = useForm({
        token,
        email,
        password: '',
        password_confirmation: '',
    });

    const submit = (e: FormEvent) => {
        e.preventDefault();
        post('/reset-password');
    };

    if (!valid) {
        return (
            <>
                <Head title="Reset link expired" />
                <AuthLayout title="Link expired" subtitle="This reset link is invalid or has already been used.">
                    <Link href="/forgot-password" className="text-xs text-foreground underline underline-offset-4">
                        Request a new link
                    </Link>
                </AuthLayout>
            </>
        );
    }

    return (
        <>
            <Head title="Reset password" />
            <AuthLayout title="Reset password" subtitle="Choose a new password.">
                <form onSubmit={submit} className="space-y-3.5">
                    <AuthField id="email" label="Email address" error={errors.email}>
                        <AuthInput
                            id="email"
                            type="email"
                            autoComplete="username"
                            value={data.email}
                            readOnly
                            error={errors.email}
                        />
                    </AuthField>
                    <PasswordField
                        id="password"
                        label="New password"
                        autoComplete="new-password"
                        value={data.password}
                        onChange={(e) => setData('password', e.target.value)}
                        error={errors.password}
                        required
                        autoFocus
                    />
                    <PasswordField
                        id="password_confirmation"
                        label="Confirm password"
                        autoComplete="new-password"
                        value={data.password_confirmation}
                        onChange={(e) => setData('password_confirmation', e.target.value)}
                        error={errors.password_confirmation}
                        required
                    />
                    <SubmitButton processing={processing} idle="Reset password" busy="Resetting..." />
                </form>
            </AuthLayout>
        </>
    );
}
