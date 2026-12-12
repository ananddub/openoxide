import { useContext } from 'react';
import { SectionHeader } from '../ListKit';
import { ContainerStatesContext } from './containerStates';
import { ServiceLogViewer } from './ServiceLogViewer';
import type { ServiceDetail } from './types';

export function LogsTab({ service }: { service: ServiceDetail }) {
    const containers = useContext(ContainerStatesContext);

    return (
        <div className="flex min-h-0 w-full flex-1 flex-col gap-5">
            <SectionHeader title="Logs" description="Live container output streamed from the server." />

            <ServiceLogViewer
                service={service}
                containers={containers}
                className="w-full flex-1 overflow-hidden rounded-xl border border-border bg-card"
            />
        </div>
    );
}
