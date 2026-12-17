import { ActiveSessions } from './ActiveSessions';
import { ApiTokens } from './ApiTokens';
import { useForm } from '@inertiajs/react';
import { Palette, Upload, User as UserIcon } from 'lucide-react';
import {
    type ChangeEvent,
    type FormEvent,
    type ReactNode,
    useEffect,
    useEffectEvent,
    useId,
    useRef,
    useState,
} from 'react';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { UserAvatar } from '../shared/UserAvatar';
import { WizardField } from '../shared/StepTimeline';
import { Button } from '../ui/button';
import { Input } from '../ui/input';

export interface AccountUser {
    id: number;
    name: string;
    email: string;
    avatar?: string | null;
    created_at: string;
}

const PRESET_PALETTES: [string, string][] = [
    ['#6366f1', '#a5b4fc'],
    ['#0ea5e9', '#7dd3fc'],
    ['#10b981', '#6ee7b7'],
    ['#f59e0b', '#fde68a'],
    ['#ef4444', '#fca5a5'],
    ['#ec4899', '#f9a8d4'],
    ['#8b5cf6', '#c4b5fd'],
    ['#14b8a6', '#99f6e4'],
];

/** Local geometric avatars, so choosing one never makes a request to a third-party service. */
const PRESET_AVATARS = PRESET_PALETTES.map(([base, accent], index) => {
    const shapes = [
        `<circle cx="32" cy="26" r="11" fill="${accent}"/><path d="M10 64c2-14 12-22 22-22s20 8 22 22z" fill="${accent}"/>`,
        `<rect x="18" y="18" width="28" height="28" rx="6" fill="${accent}" transform="rotate(${15 + index * 7} 32 32)"/>`,
        `<path d="M32 12 52 48H12z" fill="${accent}"/>`,
        `<circle cx="24" cy="32" r="12" fill="${accent}" opacity=".9"/><circle cx="42" cy="32" r="12" fill="#fff" opacity=".35"/>`,
    ];
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="${base}"/>${shapes[index % shapes.length]}</svg>`;
    return `data:image/svg+xml;utf8,${encodeURIComponent(svg)}`;
});

function isSolidColorAvatar(val?: string | null): boolean {
    return !!val && val.startsWith('#');
}

export function formatDate(iso: string): string {
    return new Date(iso).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' });
}

export function useProfileForm(user: AccountUser) {
    const form = useForm({
        name: user.name,
        email: user.email,
        avatar: user.avatar ?? '',
    });

    const syncProfile = useEffectEvent(() => {
        const values = { name: user.name, email: user.email, avatar: user.avatar ?? '' };
        if (!form.isDirty) form.setData(values);
        form.setDefaults(values);
    });

    useEffect(() => {
        syncProfile();
    }, [user.name, user.email, user.avatar]);

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.patch('/settings/profile', {
            preserveScroll: true,
            preserveState: true,
            onSuccess: (page) => {
                // The server trims and lowercases, so adopt what was actually saved.
                const saved = (page.props.auth as { user: AccountUser }).user;
                const values = { name: saved.name, email: saved.email, avatar: saved.avatar ?? '' };
                form.setDefaults(values);
                form.setData(values);
            },
        });
    };

    const discard = () => {
        form.reset();
        form.clearErrors();
    };

    return { form, submit, discard };
}

export function usePasswordForm() {
    const form = useForm({
        current_password: '',
        password: '',
        password_confirmation: '',
    });
    const formId = useId();
    const toggleRef = useRef<HTMLButtonElement>(null);
    const [open, setOpen] = useState(false);

    const close = () => {
        setOpen(false);
        form.reset();
        form.clearErrors();
        toggleRef.current?.focus();
    };

    const toggle = () => {
        if (form.processing) return;
        if (open) close();
        else setOpen(true);
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        form.patch('/settings/password', {
            preserveScroll: true,
            preserveState: true,
            onSuccess: close,
        });
    };

    return { form, formId, toggleRef, open, close, toggle, submit };
}

export function PasswordFields({ form }: { form: ReturnType<typeof usePasswordForm>['form'] }) {
    const id = useId();
    const field = (name: keyof typeof form.data, label: string, autoComplete: string, hint?: string) => (
        <WizardField label={label} htmlFor={`${id}-${name}`}>
            <Input
                id={`${id}-${name}`}
                type="password"
                required
                minLength={name === 'password' ? 8 : undefined}
                autoComplete={autoComplete}
                value={form.data[name]}
                onChange={(e) => form.setData(name, e.target.value)}
            />
            {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
            <FieldError message={form.errors[name]} />
        </WizardField>
    );

    return (
        <>
            {field('current_password', 'Current password', 'current-password')}
            {field('password', 'New password', 'new-password', 'At least 8 characters.')}
            {field('password_confirmation', 'Confirm new password', 'new-password')}
        </>
    );
}

export function AccountForms({ user, passwordChangedAt }: { user: AccountUser; passwordChangedAt?: string }) {
    const { form: profileForm, submit: handleProfileSubmit, discard } = useProfileForm(user);
    const password = usePasswordForm();
    const passwordForm = password.form;

    const memberSince = user.created_at ? formatDate(user.created_at) : '—';

    return (
        <div className="@container">
            <div className="flex w-full max-w-5xl flex-col">
                <SettingsSection title="Profile" description="How you appear in the panel and the audit log.">
                    <form onSubmit={handleProfileSubmit} className="overflow-hidden rounded-xl border bg-card">
                        <div className="flex items-center gap-3 p-4 @lg:gap-4 @lg:p-5">
                            <UserAvatar avatar={profileForm.data.avatar} size="xl" />
                            <div className="min-w-0 flex-1">
                                <p className="truncate text-base font-semibold tracking-[-0.01em] text-foreground">
                                    {profileForm.data.name.trim() || 'Unnamed'}
                                </p>
                                <p className="truncate text-xs text-muted-foreground">
                                    Owner · Member since {memberSince}
                                </p>
                            </div>
                        </div>

                        <div className="divide-y divide-border/60 border-t border-border/60">
                            <FieldRow label="Avatar">
                                <AvatarPicker
                                    avatarValue={profileForm.data.avatar}
                                    onChange={(val) => profileForm.setData('avatar', val)}
                                />
                                <FieldError message={profileForm.errors.avatar} />
                            </FieldRow>
                            <FieldRow label="Full name" htmlFor="name">
                                <Input
                                    id="name"
                                    required
                                    autoComplete="name"
                                    className="max-w-sm"
                                    value={profileForm.data.name}
                                    onChange={(e) => profileForm.setData('name', e.target.value)}
                                />
                                <FieldError message={profileForm.errors.name} />
                            </FieldRow>
                            <FieldRow label="Email" htmlFor="email">
                                <Input
                                    id="email"
                                    type="email"
                                    required
                                    autoComplete="email"
                                    className="max-w-sm"
                                    value={profileForm.data.email}
                                    onChange={(e) => profileForm.setData('email', e.target.value)}
                                />
                                <p className="text-xs text-muted-foreground">You sign in with this address.</p>
                                <FieldError message={profileForm.errors.email} />
                            </FieldRow>
                        </div>

                        {profileForm.isDirty && (
                            <div className="flex animate-in flex-wrap items-center justify-end gap-2 border-t border-border/60 bg-muted/30 px-4 py-3 duration-200 @lg:px-5 fade-in-0">
                                <span className="mr-auto text-xs text-muted-foreground">Unsaved changes</span>
                                <Button type="button" variant="ghost" size="sm" onClick={discard}>
                                    Discard
                                </Button>
                                <Button type="submit" size="sm" disabled={profileForm.processing}>
                                    {profileForm.processing ? 'Saving…' : 'Save changes'}
                                </Button>
                            </div>
                        )}
                    </form>
                </SettingsSection>

                <SettingsSection title="Security" description="How you get into your account.">
                    <div className="rounded-xl border bg-card">
                        <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3.5 @lg:px-5">
                            <div className="min-w-0">
                                <p className="text-[13px] font-medium text-foreground">Password</p>
                                <p className="mt-0.5 text-xs text-muted-foreground">
                                    {passwordChangedAt
                                        ? `Last changed ${formatDate(passwordChangedAt)}`
                                        : 'Use one you don’t use anywhere else.'}
                                </p>
                            </div>
                            <Button
                                ref={password.toggleRef}
                                type="button"
                                variant="outline"
                                size="sm"
                                aria-expanded={password.open}
                                aria-controls={password.formId}
                                aria-disabled={passwordForm.processing}
                                onClick={password.toggle}
                            >
                                Change password
                            </Button>
                        </div>
                        <form
                            id={password.formId}
                            hidden={!password.open}
                            onSubmit={password.submit}
                            className="border-t border-border/60"
                        >
                            <div className="max-w-md space-y-4 px-4 py-4 @lg:px-5">
                                <PasswordFields form={passwordForm} />
                            </div>
                            <div className="flex flex-wrap justify-end gap-2 border-t border-border/60 px-4 py-3 @lg:px-5">
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    onClick={password.close}
                                    disabled={passwordForm.processing}
                                >
                                    Cancel
                                </Button>
                                <Button type="submit" size="sm" disabled={passwordForm.processing}>
                                    {passwordForm.processing ? 'Updating…' : 'Update password'}
                                </Button>
                            </div>
                        </form>
                    </div>
                    <ActiveSessions />
                </SettingsSection>

                <SettingsSection title="API access" description="Let scripts and other services call the API.">
                    <ApiTokens />
                </SettingsSection>
            </div>
        </div>
    );
}

function SettingsSection({
    title,
    description,
    children,
}: {
    title: string;
    description: string;
    children: ReactNode;
}) {
    return (
        <section className="grid gap-x-10 gap-y-3 border-border/60 py-5 first:pt-0 last:pb-0 not-first:border-t @lg:py-6 @3xl:grid-cols-[220px_minmax(0,1fr)]">
            <div>
                <h2 className="text-sm font-semibold text-foreground">{title}</h2>
                <p className="mt-1 text-xs leading-relaxed text-muted-foreground">{description}</p>
            </div>
            <div className="min-w-0">{children}</div>
        </section>
    );
}

function FieldRow({ label, htmlFor, children }: { label: string; htmlFor?: string; children: ReactNode }) {
    const Label = htmlFor ? 'label' : 'span';
    return (
        <div className="grid gap-x-4 gap-y-2 px-4 py-3.5 @lg:grid-cols-[120px_minmax(0,1fr)] @lg:px-5 @lg:py-4">
            <Label htmlFor={htmlFor} className="text-[13px] leading-5 font-medium text-foreground @lg:leading-9">
                {label}
            </Label>
            <div className="min-w-0 space-y-1.5">{children}</div>
        </div>
    );
}

export function FieldError({ message }: { message?: string }) {
    return message ? <p className="text-xs text-destructive">{message}</p> : null;
}

export function AvatarPicker({ avatarValue, onChange }: { avatarValue: string; onChange: (value: string) => void }) {
    const colorInputRef = useRef<HTMLInputElement>(null);
    const fileInputRef = useRef<HTMLInputElement>(null);
    const uploadHintId = useId();

    const handleImageFileUpload = (e: ChangeEvent<HTMLInputElement>) => {
        const file = e.target.files?.[0];
        if (!file) return;
        if (file.size > 2 * 1024 * 1024) {
            toast.error('Image size must be less than 2MB');
            return;
        }
        const reader = new FileReader();
        reader.onload = (event) => {
            onChange(event.target?.result as string);
            toast.success('Avatar image loaded');
        };
        reader.readAsDataURL(file);
    };

    const swatch =
        'flex aspect-square w-full max-w-11 cursor-pointer items-center justify-center overflow-hidden rounded-full bg-muted text-muted-foreground ring-offset-2 ring-offset-card outline-none transition-shadow hover:ring-1 hover:ring-border focus-visible:ring-2 focus-visible:ring-ring';
    const selected = 'ring-2 ring-primary hover:ring-2 hover:ring-primary';
    const isColor = isSolidColorAvatar(avatarValue);
    const isUpload = avatarValue.startsWith('data:');

    return (
        <div className="max-w-md space-y-4">
            <div role="group" aria-label="Avatar options" className="grid grid-cols-5 justify-items-center gap-2.5">
                <button
                    type="button"
                    onClick={() => onChange('')}
                    aria-label="Use default user icon"
                    aria-pressed={!avatarValue}
                    className={cn(swatch, !avatarValue && selected)}
                >
                    <UserIcon className="size-4" />
                </button>

                {PRESET_AVATARS.map((url, index) => (
                    <button
                        key={url}
                        type="button"
                        onClick={() => onChange(url)}
                        aria-label={`Preset avatar ${index + 1}`}
                        aria-pressed={avatarValue === url}
                        className={cn(swatch, avatarValue === url && selected)}
                    >
                        <img src={url} alt="" className="size-full object-cover" />
                    </button>
                ))}

                <span className="relative w-full max-w-11">
                    <button
                        type="button"
                        onClick={() => colorInputRef.current?.click()}
                        aria-label="Pick color"
                        aria-pressed={isColor}
                        className={cn(swatch, isColor && selected)}
                        style={{ backgroundColor: isColor ? avatarValue : undefined }}
                    >
                        {!isColor && <Palette className="size-4" />}
                    </button>
                    <input
                        ref={colorInputRef}
                        type="color"
                        tabIndex={-1}
                        aria-hidden
                        className="pointer-events-none absolute inset-0 size-full opacity-0"
                        value={isColor ? avatarValue : '#3b82f6'}
                        onChange={(e) => onChange(e.target.value)}
                    />
                </span>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-2 border-t border-border/60 pt-3">
                <span id={uploadHintId} className="text-xs text-muted-foreground">
                    Up to 2 MB
                </span>
                <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    className="ml-auto"
                    aria-describedby={uploadHintId}
                    onClick={() => fileInputRef.current?.click()}
                >
                    <Upload className="size-3.5" />
                    {isUpload ? 'Replace image' : 'Upload image'}
                </Button>
                <input
                    ref={fileInputRef}
                    type="file"
                    accept="image/*"
                    className="hidden"
                    onChange={handleImageFileUpload}
                />
            </div>
        </div>
    );
}
