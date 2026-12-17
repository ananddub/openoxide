import { Head, useForm } from '@inertiajs/react';
import type { FormEvent } from 'react';
import { AuthField, AuthInput, PasswordField, SubmitButton } from '../../components/AuthFields';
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
            <Head title="Set up OpenOxide" />
            <AuthLayout title="Create admin account" subtitle="First-time setup.">
                <form onSubmit={submit} className="space-y-3.5">
                    <AuthField id="name" label="Name" error={errors.name}>
                        <AuthInput
                            id="name"
                            type="text"
                            autoComplete="name"
                            value={data.name}
                            onChange={(e) => setData('name', e.target.value)}
                            placeholder="Alex Rivera"
                            error={errors.name}
                            required
                            autoFocus
                        />
                    </AuthField>

                    <AuthField id="email" label="Email address" error={errors.email}>
                        <AuthInput
                            id="email"
                            type="email"
                            autoComplete="email"
                            value={data.email}
                            onChange={(e) => setData('email', e.target.value)}
                            placeholder="you@example.com"
                            error={errors.email}
                            required
                        />
                    </AuthField>

                    <PasswordField
                        id="password"
                        label="Password"
                        autoComplete="new-password"
                        value={data.password}
                        onChange={(e) => setData('password', e.target.value)}
                        placeholder="At least 8 characters"
                        hint="Use 8 or more characters."
                        error={errors.password}
                        required
                    />

                    <PasswordField
                        id="password_confirmation"
                        label="Confirm password"
                        autoComplete="new-password"
                        value={data.password_confirmation}
                        onChange={(e) => setData('password_confirmation', e.target.value)}
                        placeholder="Repeat your password"
                        error={errors.password_confirmation}
                        required
                    />

                    <SubmitButton processing={processing} idle="Create admin account" busy="Creating account..." />
                </form>
            </AuthLayout>
        </>
    );
}
