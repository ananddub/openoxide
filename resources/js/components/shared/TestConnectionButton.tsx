import { Check, Loader2, PlugZap, X } from 'lucide-react';
import type { ComponentProps } from 'react';
import type { TestStatus } from '../../lib/connectionTest';
import { Button } from '../ui/button';

export const TEST_CONNECTION_LABEL = 'Test connection';

export function testConnectionLabel(testing: boolean): string {
    return testing ? 'Testing…' : TEST_CONNECTION_LABEL;
}

/** Icon for any "test connection" control: spinner while pending, optionally the last result. */
export function TestConnectionIcon({
    testing,
    result,
    className = 'size-3.5',
}: {
    testing: boolean;
    result?: TestStatus;
    className?: string;
}) {
    if (testing) return <Loader2 className={`${className} animate-spin`} />;
    if (result === 'success') return <Check className={`${className} text-emerald-700 dark:text-emerald-400`} />;
    if (result === 'failed') return <X className={`${className} text-rose-700 dark:text-rose-400`} />;
    return <PlugZap className={className} />;
}

type TestConnectionButtonProps = Omit<ComponentProps<typeof Button>, 'children'> & {
    testing: boolean;
    /** Show the last result in the label (wizard footers). */
    result?: TestStatus;
};

export function TestConnectionButton({
    testing,
    result,
    variant = 'outline',
    size = 'icon',
    disabled,
    ...props
}: TestConnectionButtonProps) {
    let label = testConnectionLabel(testing);
    if (!testing && result === 'success') label = 'Connection verified';
    if (!testing && result === 'failed') label = 'Retry test';

    return (
        <Button
            type="button"
            variant={variant}
            size={size}
            disabled={testing || disabled}
            title={label}
            aria-label={label}
            {...props}
        >
            <TestConnectionIcon testing={testing} result={result} className="size-4" />
        </Button>
    );
}
