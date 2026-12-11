import { toast } from './toast';

export type TestStatus = 'testing' | 'success' | 'failed' | undefined;

export type ConnectionTestResult = { ok: boolean; message: string };

export function toastConnectionTestResult({ ok, message }: ConnectionTestResult): void {
    if (ok) toast.success(message);
    else toast.error(message);
}

type ConnectionTestFeedback = {
    successMessage?: string;
    failureMessage?: string;
    requestErrorMessage?: string;
    strictSuccess?: boolean;
    fixedSuccessMessage?: boolean;
    onResult: (result: ConnectionTestResult) => void;
    afterToast?: () => void;
};

export function connectionTestFeedback({
    successMessage = 'Connection test passed',
    failureMessage = 'Connection test failed',
    requestErrorMessage,
    strictSuccess = false,
    fixedSuccessMessage = false,
    onResult,
    afterToast,
}: ConnectionTestFeedback) {
    const report = (result: ConnectionTestResult) => {
        onResult(result);
        toastConnectionTestResult(result);
        afterToast?.();
    };

    return {
        onSuccess: (response: unknown) => {
            const body = response as Partial<ConnectionTestResult> | null | undefined;
            const ok = strictSuccess ? body?.ok === true : Boolean(body?.ok);
            const fallback = ok ? successMessage : failureMessage;
            const message = ok && fixedSuccessMessage ? fallback : body?.message || fallback;
            report({ ok, message });
        },
        onError: (errors: unknown) => {
            const body = errors as { message?: string };
            report({ ok: false, message: requestErrorMessage ?? (body.message || failureMessage) });
        },
    };
}

export function savedStatusToTestStatus(saved?: string | null): TestStatus {
    if (saved === 'succeeded') return 'success';
    if (saved === 'failed') return 'failed';
    return undefined;
}

export function statusDotClass(status: TestStatus): string {
    if (status === 'testing') return 'bg-amber-500 animate-pulse';
    if (status === 'success') return 'bg-emerald-500';
    if (status === 'failed') return 'bg-rose-500';
    return 'bg-zinc-400/80 dark:bg-zinc-500';
}

export function testStatusLabel(status: TestStatus): string {
    if (status === 'testing') return 'Testing';
    if (status === 'success') return 'Connected';
    if (status === 'failed') return 'Failed';
    return 'Not tested';
}
