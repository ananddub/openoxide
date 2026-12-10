import { ActiveSessions } from './ActiveSessions';
import { ApiTokens } from './ApiTokens';
import { Pencil } from 'lucide-react';
import { type ReactNode, useId, useState } from 'react';
import { UserAvatar } from '../shared/UserAvatar';
import { Button } from '../ui/button';
import { Input } from '../ui/input';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import {
    type AccountUser,
    AvatarPicker,
    FieldError,
    formatDate,
    PasswordFields,
    usePasswordForm,
    useProfileForm,
} from './AccountForms';

export function AccountSheet({
    user,
    open,
    onOpenChange,
}: {
    user: AccountUser;
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent
                side="right"
                className="data-[side=right]:max-w-[min(460px,calc(100%-1.5rem))] sm:data-[side=right]:max-w-[460px]"
            >
                <SheetHeader className="shrink-0 py-4 pr-14 pl-5">
                    <SheetTitle className="text-base">Account</SheetTitle>
                    <SheetDescription className="sr-only">Manage your profile and how you sign in.</SheetDescription>
                </SheetHeader>
                <AccountPanel user={user} />
            </SheetContent>
        </Sheet>
    );
}

function AccountPanel({ user }: { user: AccountUser }) {
    const { form, submit, discard } = useProfileForm(user);
    const password = usePasswordForm();
    const [pickerOpen, setPickerOpen] = useState(false);
    const profileFormId = useId();
    const pickerId = useId();
    const nameId = useId();
    const emailId = useId();

    return (
        <>
            <div className="min-h-0 flex-1 overflow-y-auto">
                <div className="flex items-center gap-4 px-5 py-5">
                    <button
                        type="button"
                        onClick={() => setPickerOpen(!pickerOpen)}
                        aria-label="Change avatar"
                        aria-expanded={pickerOpen}
                        aria-controls={pickerId}
                        className="relative shrink-0 cursor-pointer rounded-full outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                        <UserAvatar avatar={form.data.avatar} size="xl" />
                        <span className="absolute -right-0.5 -bottom-0.5 flex size-6 items-center justify-center rounded-full border border-border bg-card text-muted-foreground">
                            <Pencil className="size-3" />
                        </span>
                    </button>
                    <div className="min-w-0">
                        <p className="truncate text-base font-semibold tracking-[-0.01em] text-foreground">
                            {form.data.name.trim() || 'Unnamed'}
                        </p>
                        <p className="truncate text-[13px] text-muted-foreground">{user.email}</p>
                        <p className="mt-0.5 truncate text-xs text-muted-foreground">
                            Owner{user.created_at && ` · Member since ${formatDate(user.created_at)}`}
                        </p>
                    </div>
                </div>

                <div id={pickerId} hidden={!pickerOpen} className="mx-5 mb-5 rounded-xl border bg-card p-4">
                    <AvatarPicker avatarValue={form.data.avatar} onChange={(val) => form.setData('avatar', val)} />
                </div>
                {form.errors.avatar && (
                    <div className="px-5 pb-4">
                        <FieldError message={form.errors.avatar} />
                    </div>
                )}

                <Section title="Profile">
                    <form id={profileFormId} onSubmit={submit} className="space-y-4">
                        <Field label="Full name" htmlFor={nameId} error={form.errors.name}>
                            <Input
                                id={nameId}
                                required
                                autoComplete="name"
                                value={form.data.name}
                                onChange={(e) => form.setData('name', e.target.value)}
                            />
                        </Field>
                        <Field
                            label="Email"
                            htmlFor={emailId}
                            hint="You sign in with this address."
                            error={form.errors.email}
                        >
                            <Input
                                id={emailId}
                                type="email"
                                required
                                autoComplete="email"
                                value={form.data.email}
                                onChange={(e) => form.setData('email', e.target.value)}
                            />
                        </Field>
                    </form>
                </Section>

                <Section title="Security">
                    <div className="flex items-center justify-between gap-3">
                        <div className="min-w-0">
                            <p className="text-[13px] font-medium text-foreground">Password</p>
                            <p className="mt-0.5 text-xs text-muted-foreground">Use one you don’t use anywhere else.</p>
                        </div>
                        <Button
                            ref={password.toggleRef}
                            type="button"
                            variant="outline"
                            size="sm"
                            aria-expanded={password.open}
                            aria-controls={password.formId}
                            aria-disabled={password.form.processing}
                            onClick={password.toggle}
                        >
                            {password.open ? 'Cancel' : 'Change'}
                        </Button>
                    </div>
                    <form id={password.formId} hidden={!password.open} onSubmit={password.submit} className="mt-4">
                        <div className="space-y-4">
                            <PasswordFields form={password.form} />
                            <Button type="submit" size="sm" className="w-full" disabled={password.form.processing}>
                                {password.form.processing ? 'Updating…' : 'Update password'}
                            </Button>
                        </div>
                    </form>
                    <div className="mt-4">
                        <ActiveSessions />
                    </div>
                </Section>

                <Section title="API access">
                    <ApiTokens />
                </Section>
            </div>

            {form.isDirty && (
                <SheetFooter className="shrink-0 animate-in gap-2 rounded-b-[14px] px-5 py-3 duration-200 fade-in-0">
                    <span className="mr-auto text-xs text-muted-foreground">Unsaved profile changes</span>
                    <Button type="button" variant="ghost" size="sm" onClick={discard} disabled={form.processing}>
                        Discard
                    </Button>
                    <Button type="submit" form={profileFormId} size="sm" disabled={form.processing}>
                        {form.processing ? 'Saving…' : 'Save changes'}
                    </Button>
                </SheetFooter>
            )}
        </>
    );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="border-t border-border/60 px-5 py-5">
            <h3 className="mb-3 text-xs font-medium text-muted-foreground">{title}</h3>
            {children}
        </section>
    );
}

function Field({
    label,
    htmlFor,
    hint,
    error,
    children,
}: {
    label: string;
    htmlFor: string;
    hint?: string;
    error?: string;
    children: ReactNode;
}) {
    return (
        <div className="space-y-1.5">
            <label htmlFor={htmlFor} className="block text-xs font-semibold text-foreground">
                {label}
            </label>
            {children}
            {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
            <FieldError message={error} />
        </div>
    );
}
