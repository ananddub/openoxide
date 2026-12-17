import { Layers, Loader2 } from 'lucide-react';
import { useState } from 'react';
import { toast } from '../../../lib/toast';
import { Button } from '../../ui/button';
import { Popover, PopoverContent, PopoverTrigger } from '../../ui/popover';
import { INPUT_CLS, type ServiceDetail } from '../types';
import { scaleService } from './api';

/** The Replicas badge of a Swarm service; opens a field that scales it in place. */
export function ScalePopover({ service, onScaled }: { service: ServiceDetail; onScaled?: (replicas: number) => void }) {
    const [value, setValue] = useState(String(service.replicas));
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<string | null>(null);

    const apply = async () => {
        const replicas = Number(value);
        if (!Number.isInteger(replicas) || replicas < 0 || replicas > 1000) {
            setError('Enter a whole number from 0 to 1000.');
            return;
        }
        setBusy(true);
        setError(null);
        const result = await scaleService(service.id, replicas);
        setBusy(false);
        if (!result.ok) {
            setError(result.errors.replicas ?? result.message);
            return;
        }
        toast.success(result.data.converged ? `Scaled to ${replicas}.` : `Scaling to ${replicas}…`);
        onScaled?.(replicas);
    };

    return (
        <Popover>
            <PopoverTrigger
                render={
                    <button
                        type="button"
                        className="inline-flex items-center gap-1 text-xs text-muted-foreground transition-colors hover:text-foreground"
                        aria-label="Scale replicas"
                    />
                }
            >
                <Layers className="size-3" />
                Replicas {service.replicas}
            </PopoverTrigger>
            <PopoverContent align="end" className="w-60 p-3">
                <label className="flex flex-col gap-1.5 text-xs font-medium text-foreground">
                    Replicas
                    <input
                        type="number"
                        min={0}
                        max={1000}
                        value={value}
                        onChange={(event) => setValue(event.target.value)}
                        className={INPUT_CLS}
                    />
                </label>
                {error && <p className="mt-1.5 text-xs text-red-600 dark:text-red-400">{error}</p>}
                <Button type="button" size="sm" className="mt-2.5 w-full" disabled={busy} onClick={() => void apply()}>
                    {busy && <Loader2 className="size-3.5 animate-spin" />}
                    Scale
                </Button>
            </PopoverContent>
        </Popover>
    );
}
