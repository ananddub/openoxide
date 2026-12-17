import { router } from '@inertiajs/react';
import { useEffect, useRef, useState } from 'react';
import { useServiceSecrets } from '../../lib/serviceSecrets';
import { toast } from '../../lib/toast';
import { type EnvRow, EnvRowsCard, parseEnv, serializeEnv } from '../projects/EnvRowsCard';
import {
    VARIABLES_BODY_CLS,
    VARIABLES_FOOTER_CLS,
    VARIABLES_SHEET_CLS,
    VariablesSheetHeader,
} from '../projects/VariablesSheetHeader';
import { ServiceIcon } from '../shared/ServiceIcon';
import { Button } from '../ui/button';
import { Sheet, SheetContent, SheetFooter } from '../ui/sheet';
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

function EnvironmentSheetBody({ service, open }: { service: ServiceDetail; open: boolean }) {
    const { secrets, failed } = useServiceSecrets(service.id, open);
    const loaded = secrets !== null;
    const [savedEnv, setSavedEnv] = useState<string | null>(null);
    const original = savedEnv ?? secrets?.env_vars ?? '';
    const [rows, setRows] = useState<EnvRow[]>([]);
    const [saving, setSaving] = useState(false);
    const [saved, setSaved] = useState(false);
    // Stays mounted so it can slide out; re-sync the rows from the saved env each time it loads.
    const [syncedFrom, setSyncedFrom] = useState<typeof secrets>(null);
    if (secrets !== syncedFrom) {
        setSyncedFrom(secrets);
        setSavedEnv(null);
        setRows(parseEnv(original));
        setSaved(false);
    }

    const isModified = loaded && serializeEnv(rows) !== serializeEnv(parseEnv(original));

    const handleSave = () => {
        setSaving(true);
        router.patch(
            `/services/${service.id}`,
            { ...baseUpdatePayload(service), env_vars: serializeEnv(rows) },
            {
                preserveScroll: true,
                onSuccess: () => {
                    setSavedEnv(serializeEnv(rows));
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
        if (open && !saving && isModified) handleSave();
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

    const fileName = envFileName(service);

    return (
        <SheetContent className={VARIABLES_SHEET_CLS}>
            <VariablesSheetHeader state={isModified ? 'unsaved' : saved ? 'saved' : null} fileName={fileName}>
                <span className="flex items-center gap-1.5 font-medium text-foreground">
                    <ServiceIcon service={service} className="size-4" />
                    {service.name}
                </span>
                <span>Injected at build and runtime</span>
            </VariablesSheetHeader>

            <div className={VARIABLES_BODY_CLS}>
                {loaded ? (
                    <EnvRowsCard rows={rows} onRowsChange={setRows} fileName={fileName} flush />
                ) : (
                    <p className="p-4 text-xs text-muted-foreground">
                        {failed ? 'Could not load the environment variables.' : 'Loading…'}
                    </p>
                )}
            </div>

            <SheetFooter className={VARIABLES_FOOTER_CLS}>
                <p className="mr-auto text-xs text-muted-foreground">Redeploy or rebuild to apply changes.</p>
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
            <EnvironmentSheetBody service={service} open={open} />
        </Sheet>
    );
}
