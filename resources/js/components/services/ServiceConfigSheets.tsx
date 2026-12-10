import { BuildSettingsSheet, DatabaseCredentialsSheet } from './ConfigSheets';
import { EnvironmentSheet } from './EnvironmentSheet';
import { ComposeSourceSheet, SourceSettingsSheet } from './SourceSheets';
import type { GitProviderItem, RegistryItem, ServerItem, ServiceDetail } from './types';

/** `source` is the credentials sheet for a database. */
export type ConfigSheet = 'env' | 'source' | 'build';

export function ServiceConfigSheets({
    service,
    servers,
    gitProviders,
    registries,
    sheet,
    onClose,
}: {
    service: ServiceDetail;
    servers: ServerItem[];
    gitProviders: GitProviderItem[];
    registries: RegistryItem[];
    sheet: ConfigSheet | null;
    onClose: () => void;
}) {
    const onOpenChange = (open: boolean) => {
        if (!open) onClose();
    };

    return (
        <>
            {service.kind === 'app' && (
                <>
                    <SourceSettingsSheet
                        service={service}
                        gitProviders={gitProviders}
                        registries={registries}
                        open={sheet === 'source'}
                        onOpenChange={onOpenChange}
                    />
                    <BuildSettingsSheet service={service} open={sheet === 'build'} onOpenChange={onOpenChange} />
                </>
            )}

            {service.kind === 'compose' && (
                <ComposeSourceSheet
                    service={service}
                    gitProviders={gitProviders}
                    open={sheet === 'source'}
                    onOpenChange={onOpenChange}
                />
            )}

            {service.kind === 'database' && (
                <DatabaseCredentialsSheet
                    service={service}
                    servers={servers}
                    open={sheet === 'source'}
                    onOpenChange={onOpenChange}
                />
            )}

            <EnvironmentSheet open={sheet === 'env'} onOpenChange={onOpenChange} service={service} />
        </>
    );
}
