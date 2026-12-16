import { Globe, type LucideIcon } from 'lucide-react';
import { cn } from '../../lib/utils';
import { Activity } from 'lucide-react';
import { TONE_STYLE, type DeploymentTone } from '../../lib/deployment-format';
import type { SearchSelectOption } from '../ui/search-select';

export type DotTone = 'success' | 'danger' | 'warning' | 'info' | 'muted';

const DOT_CLASS: Record<DotTone, string> = {
    success: 'bg-emerald-500',
    danger: 'bg-rose-500',
    warning: 'bg-amber-500',
    info: 'bg-sky-500',
    muted: 'bg-muted-foreground/50',
};

/** A status dot centred in an icon-sized box, so it lines up with Lucide icons in the same list. */
export function StatusDot({
    tone,
    pulse = false,
    dotClass,
}: {
    tone?: DotTone;
    pulse?: boolean;
    /** Raw background class, for palettes such as deployment tones that are not a DotTone. */
    dotClass?: string;
}) {
    return (
        <span className="flex size-4 shrink-0 items-center justify-center">
            <span
                className={cn('size-2 rounded-full', dotClass ?? DOT_CLASS[tone ?? 'muted'], pulse && 'animate-pulse')}
            />
        </span>
    );
}

/** A dropdown option led by a status dot. */
export const dotOption = (value: string, label: string, tone: DotTone, pulse = false): SearchSelectOption => ({
    value,
    label,
    icon: <StatusDot tone={tone} pulse={pulse} />,
});

/** A dropdown option led by a muted Lucide icon. */
export const iconOption = <T extends string = string>(
    value: T,
    label: string,
    Icon: LucideIcon,
    detail?: string,
): SearchSelectOption & { value: T } => ({
    value,
    label,
    detail,
    icon: <Icon className="text-muted-foreground" />,
});

/** The unfiltered first row of a filter menu. */
export const allOption = <T extends string = string>(
    value: T,
    label: string,
    Icon: LucideIcon = Globe,
): SearchSelectOption & { value: T } => iconOption(value, label, Icon);

/** A deployment-status option coloured like the status pills. */
export const deploymentToneOption = (value: string, tone: DeploymentTone): SearchSelectOption => ({
    value,
    label: TONE_STYLE[tone].label,
    icon: <StatusDot dotClass={TONE_STYLE[tone].dot} pulse={TONE_STYLE[tone].pulse} />,
});

export const allStatusesOption = () => allOption('all', 'All statuses', Activity);
