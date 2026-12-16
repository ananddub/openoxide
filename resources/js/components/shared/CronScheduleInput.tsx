import { Autocomplete } from '@base-ui/react/autocomplete';
import { useState } from 'react';
import { CRON_PRESETS, cronError, describeCron } from '../../lib/cron';
import { cn } from '../../lib/utils';
import { Input } from '../ui/input';

type Preset = (typeof CRON_PRESETS)[number];

function suggestionsFor(value: string): Preset[] {
    const query = value.trim().replace(/\s+/g, ' ').toLowerCase();
    if (CRON_PRESETS.some((preset) => preset.expr === query)) return CRON_PRESETS;
    return CRON_PRESETS.filter((preset) => preset.label.toLowerCase().includes(query) || preset.expr.includes(query));
}

export function CronScheduleInput({
    value,
    onChange,
    timezone = 'UTC',
}: {
    value: string;
    onChange: (value: string) => void;
    timezone?: string;
}) {
    const [open, setOpen] = useState(false);
    const suggestions = suggestionsFor(value);
    const error = cronError(value);
    const description = describeCron(value, timezone);

    return (
        <div className="flex flex-col gap-1.5">
            <Autocomplete.Root
                items={suggestions}
                filter={null}
                itemToStringValue={(preset: Preset) => preset.expr}
                value={value}
                // Base UI clears the input on Escape once the list is closed; keep what was typed.
                onValueChange={(next, { reason }) => reason !== 'escape-key' && onChange(next)}
                open={open && suggestions.length > 0}
                onOpenChange={setOpen}
            >
                <Autocomplete.Input
                    render={<Input />}
                    onFocus={() => setOpen(true)}
                    placeholder="minute hour day month weekday"
                    aria-label="Cron expression"
                    aria-invalid={error !== null}
                    maxLength={64}
                    spellCheck={false}
                    className={cn('font-mono', error && 'border-destructive focus:border-destructive')}
                />
                <Autocomplete.Portal>
                    <Autocomplete.Positioner align="start" sideOffset={4} className="isolate z-50 outline-none">
                        <Autocomplete.Popup className="popup-motion max-h-[min(18rem,var(--available-height))] w-(--anchor-width) min-w-56 overflow-y-auto rounded-lg border border-border bg-popover p-1 text-popover-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02),0_8px_16px_-4px_rgba(0,0,0,0.06),0_24px_32px_-8px_rgba(0,0,0,0.08)] outline-none">
                            <Autocomplete.List>
                                {(preset: Preset) => (
                                    <Autocomplete.Item
                                        key={preset.expr}
                                        value={preset}
                                        className="flex cursor-pointer items-center justify-between gap-3 rounded-lg px-2.5 py-1.5 text-xs outline-none select-none data-highlighted:bg-accent/70 data-highlighted:text-accent-foreground"
                                    >
                                        <span className="truncate">{preset.label}</span>
                                        <span className="shrink-0 font-mono text-[11px] text-muted-foreground">
                                            {preset.expr}
                                        </span>
                                    </Autocomplete.Item>
                                )}
                            </Autocomplete.List>
                        </Autocomplete.Popup>
                    </Autocomplete.Positioner>
                </Autocomplete.Portal>
            </Autocomplete.Root>
            <p aria-live="polite" className={cn('text-[11px]', error ? 'text-destructive' : 'text-muted-foreground')}>
                {error ??
                    (description
                        ? `${description}${description.endsWith(timezone) ? '' : ` (${timezone})`}`
                        : `Custom schedule (${timezone})`)}
            </p>
        </div>
    );
}
