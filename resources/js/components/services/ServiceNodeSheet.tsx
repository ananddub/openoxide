import {
    Clock,
    DatabaseBackup,
    GitBranch,
    Globe,
    Hammer,
    KeyRound,
    type LucideIcon,
    ScrollText,
    SquareTerminal,
} from 'lucide-react';
import { cn } from '../../lib/utils';
import { Button } from '../ui/button';
import { formatUptime, useContainerSummary, useNow } from './containerStates';
import { statusToneFor, TONE_DOT } from './serviceStatus';
import { SettingsSheet, SheetGroup } from './SettingsSheet';

export interface NodeAction {
    icon: 'terminal' | 'logs' | 'env' | 'source' | 'build' | 'domain' | 'schedule' | 'backup';
    label: string;
    onClick: () => void;
}

const ICONS: Record<NodeAction['icon'], LucideIcon> = {
    terminal: SquareTerminal,
    logs: ScrollText,
    env: KeyRound,
    source: GitBranch,
    build: Hammer,
    domain: Globe,
    schedule: Clock,
    backup: DatabaseBackup,
};

interface ServiceNodeSheetProps {
    name: string;
    image?: string;
    composeService: string | null;
    stackStatus: string;
    actions: NodeAction[];
    open: boolean;
    onOpenChange: (open: boolean) => void;
}

export function ServiceNodeSheet({
    name,
    image,
    composeService,
    stackStatus,
    actions,
    open,
    onOpenChange,
}: ServiceNodeSheetProps) {
    const { status, statusLabel, since, usage, containerName } = useContainerSummary(composeService, stackStatus);
    const now = useNow();
    const facts = [
        ['Container', containerName ?? '—'],
        ['Image', image ?? 'no image'],
        ['CPU', usage?.cpu ?? '—'],
        ['Memory', usage?.mem ?? '—'],
        ['Uptime', since === null ? '—' : formatUptime(now - since)],
    ];

    return (
        <SettingsSheet
            title={name}
            description={composeService === null ? 'Service' : 'Compose service'}
            open={open}
            onOpenChange={onOpenChange}
        >
            <SheetGroup title="Container">
                <span className="flex items-center gap-2 text-sm font-semibold text-foreground">
                    <span className={cn('size-2 shrink-0 rounded-full', TONE_DOT[statusToneFor(status)])} />
                    {statusLabel}
                </span>
                <dl className="divide-y divide-border/70 text-xs">
                    {facts.map(([label, value]) => (
                        <div key={label} className="flex justify-between gap-3 py-2">
                            <dt className="text-muted-foreground">{label}</dt>
                            <dd className="min-w-0 text-right font-mono break-all text-foreground">{value}</dd>
                        </div>
                    ))}
                </dl>
            </SheetGroup>
            <SheetGroup title="Quick actions">
                <div className="grid grid-cols-2 gap-2">
                    {actions.map((action) => {
                        const Icon = ICONS[action.icon];
                        return (
                            <Button
                                key={action.label}
                                type="button"
                                variant="outline"
                                onClick={action.onClick}
                                className="justify-start gap-2 text-xs"
                            >
                                <Icon className="size-3.5" /> {action.label}
                            </Button>
                        );
                    })}
                </div>
            </SheetGroup>
        </SettingsSheet>
    );
}
