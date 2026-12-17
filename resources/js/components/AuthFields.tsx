import { CircleAlert, Eye, EyeOff, LoaderCircle } from 'lucide-react';
import { type ReactNode, useState } from 'react';

const inputClass =
    'h-9 w-full rounded-md border border-input bg-background/60 px-3 text-[13px] text-foreground transition-colors placeholder:text-muted-foreground focus:border-ring focus:ring-2 focus:ring-ring/30 focus:outline-none aria-[invalid=true]:border-danger';

export function AuthField({
    id,
    label,
    error,
    hint,
    notice,
    children,
}: {
    id: string;
    label: string;
    error?: string;
    hint?: string;
    notice?: string;
    children: ReactNode;
}) {
    return (
        <div>
            <div className="mb-1.5 flex items-center justify-between">
                <label htmlFor={id} className="text-xs font-medium text-foreground">
                    {label}
                </label>
                {notice && (
                    <span
                        role="status"
                        className="rounded border border-amber-500/30 bg-amber-500/10 px-1.5 py-px font-mono text-[10px] text-amber-600 dark:text-amber-400"
                    >
                        {notice}
                    </span>
                )}
            </div>
            <div className="relative">{children}</div>
            {hint && !error && <p className="mt-1.5 text-xs text-muted-foreground">{hint}</p>}
            {error && (
                <p id={`${id}-error`} className="mt-1.5 font-mono text-[11px] text-danger">
                    {error}
                </p>
            )}
        </div>
    );
}

export function AuthInput({ error, ...props }: React.ComponentProps<'input'> & { error?: string }) {
    return (
        <input
            {...props}
            aria-invalid={error ? true : undefined}
            aria-describedby={error ? `${props.id}-error` : undefined}
            className={inputClass}
        />
    );
}

export function PasswordField({
    id,
    label,
    error,
    hint,
    ...props
}: Omit<React.ComponentProps<'input'>, 'type'> & { id: string; label: string; error?: string; hint?: string }) {
    const [visible, setVisible] = useState(false);
    const [capsLock, setCapsLock] = useState(false);

    return (
        <AuthField id={id} label={label} error={error} hint={hint} notice={capsLock ? 'CAPS LOCK' : undefined}>
            <input
                {...props}
                id={id}
                onKeyUp={(e) => setCapsLock(e.getModifierState('CapsLock'))}
                onBlur={(e) => {
                    setCapsLock(false);
                    props.onBlur?.(e);
                }}
                type={visible ? 'text' : 'password'}
                aria-invalid={error ? true : undefined}
                aria-describedby={error ? `${id}-error` : undefined}
                className={`${inputClass} pr-9`}
            />
            <button
                type="button"
                onClick={() => setVisible((v) => !v)}
                aria-label={visible ? 'Hide password' : 'Show password'}
                aria-pressed={visible}
                className="absolute top-1/2 right-1 flex size-7 -translate-y-1/2 items-center justify-center rounded text-muted-foreground transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/40 focus-visible:outline-none"
            >
                {visible ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
            </button>
        </AuthField>
    );
}

export function AuthError({ message }: { message?: string }) {
    if (!message) return null;
    return (
        <div
            role="alert"
            className="flex items-start gap-2 rounded-md border border-danger-border bg-danger-bg px-3 py-2 font-mono text-[11px] text-danger"
        >
            <CircleAlert className="mt-px size-3.5 shrink-0" />
            {message}
        </div>
    );
}

export function SubmitButton({ processing, idle, busy }: { processing: boolean; idle: string; busy: string }) {
    return (
        <button
            type="submit"
            disabled={processing}
            className="flex h-9 w-full items-center justify-center gap-2 rounded-md bg-primary px-4 text-[13px] font-medium text-primary-foreground transition-opacity hover:opacity-90 disabled:opacity-60"
        >
            {processing && <LoaderCircle className="size-3.5 animate-spin" />}
            {processing ? busy : idle}
        </button>
    );
}
