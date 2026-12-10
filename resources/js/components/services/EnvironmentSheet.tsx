import { router } from '@inertiajs/react';
import { Check } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { toast } from '../../lib/toast';
import { type EnvRow, EnvRowsCard, parseEnv, serializeEnv } from '../projects/EnvRowsCard';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { baseUpdatePayload, type ServiceDetail } from './types';

interface EnvironmentSheetProps {
    open: boolean;
    onOpenChange: (open: boolean) => void;
    service: ServiceDetail;
}

function envFileName(service: ServiceDetail) {
    const slug = service.name
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '');
    return `${slug || 'service'}.env`;
}

function EnvironmentSheetBody({ service }: { service: ServiceDetail }) {
    const original = String(service.env_vars || '');
    const [rows, setRows] = useState<EnvRow[]>(() => parseEnv(original));
    const [saving, setSaving] = useState(false);
    const [saved, setSaved] = useState(false);

    const isModified = serializeEnv(rows) !== serializeEnv(parseEnv(original));

    const handleSave = () => {
        setSaving(true);
        router.patch(
            `/services/${service.id}`,
            { ...baseUpdatePayload(service), env_vars: serializeEnv(rows) },
            {
                preserveScroll: true,
                onSuccess: () => {
                    setSaved(true);
                    setTimeout(() => setSaved(false), 2000);
                },
                onError: (errors) => toast.error(Object.values(errors)[0] ?? 'Failed to save environment variables'),
                onFinish: () => setSaving(false),
            },
        );
    };

    const saveRef = useRef<() => void>(() => {});
    saveRef.current = () => {
        if (!saving && isModified) handleSave();
    };
    useEffect(() => {
        const onKey = (e: KeyboardEvent) => {
            if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 's') {
                e.preventDefault();
                saveRef.current();
            }
        };
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, []);

    return (
        <SheetContent className="gap-0 p-0 sm:data-[side=right]:w-[640px]">
            <SheetHeader className="px-5 pt-5 pb-4">
                <SheetTitle>Environment variables</SheetTitle>
                <SheetDescription>
                    KEY=VALUE pairs injected at build and runtime — redeploy or rebuild this service to apply them.
                </SheetDescription>
            </SheetHeader>

            <div className="flex min-h-0 flex-1 flex-col overflow-y-auto px-5 pt-4 pb-5">
                <EnvRowsCard
                    rows={rows}
                    onRowsChange={setRows}
                    fileName={envFileName(service)}
                    isModified={isModified}
                />
            </div>

            <SheetFooter className="px-5 py-4">
                {saved && (
                    <span className="mr-auto flex items-center gap-1 text-xs font-medium text-emerald-700 dark:text-emerald-400">
                        <Check className="size-3.5" /> Saved
                    </span>
                )}
                <Button
                    type="button"
                    onClick={handleSave}
                    disabled={saving || !isModified}
                    className="h-8 px-4 text-xs"
                >
                    {saving ? 'Saving…' : 'Save'}
                </Button>
            </SheetFooter>
        </SheetContent>
    );
}

export function EnvironmentSheet({ open, onOpenChange, service }: EnvironmentSheetProps) {
    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            {open && <EnvironmentSheetBody service={service} />}
        </Sheet>
    );
}
