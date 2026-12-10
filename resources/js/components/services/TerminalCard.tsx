import { Terminal, X } from 'lucide-react';
import { useState } from 'react';
import { ServerTerminalModal } from '../ServerTerminalModal';
import { terminalTarget } from '../shared/compose';
import { Button } from '../ui/button';
import type { ServerItem, ServiceDetail } from './types';
import { ServiceIcon } from '../shared/ServiceIcon';

interface TerminalCardProps {
    service: ServiceDetail;
    server: ServerItem | null;
    onClose: () => void;
}

export function TerminalCard({ service, server, onClose }: TerminalCardProps) {
    const [modalOpen, setModalOpen] = useState(false);
    const target = terminalTarget(service);
    const [firstService] = target.composeServices;

    return (
        <section className="overflow-hidden rounded-xl border border-border bg-card shadow-sm">
            <div className="flex items-center justify-between border-b border-border px-5 py-3">
                <div className="flex items-center gap-2 text-sm font-semibold text-foreground">
                    <Terminal className="size-4 text-primary" />
                    <span>Container Terminal ·</span>
                    <ServiceIcon service={service} className="size-4" />
                    <span>{service.name}</span>
                </div>
                <div className="flex items-center gap-2">
                    {server && (
                        <Button
                            type="button"
                            size="sm"
                            variant="outline"
                            onClick={() => setModalOpen(true)}
                            className="h-7 gap-1.5 text-xs"
                        >
                            <Terminal className="size-3.5" />
                            Open Container Terminal ({server.name})
                        </Button>
                    )}
                    <Button
                        type="button"
                        variant="ghost"
                        size="icon"
                        onClick={onClose}
                        aria-label="Close terminal"
                        className="size-7 text-muted-foreground hover:text-foreground"
                    >
                        <X className="size-4" />
                    </Button>
                </div>
            </div>
            <div className="bg-neutral-950 p-4 font-mono text-xs text-neutral-300">
                <p className="text-neutral-400">
                    $ {firstService ? `docker compose exec ${firstService}` : `docker exec -it ${target.containerName}`}{' '}
                    /bin/sh
                </p>
                <p className="mt-2 text-neutral-500">
                    {server
                        ? `Target host: ${server.username}@${server.host}:${server.port}. Click "Open Container Terminal" above for an interactive PTY session.`
                        : 'No server attached. Pick one at the top of this tab to open an interactive container terminal.'}
                </p>
            </div>
            <ServerTerminalModal
                server={modalOpen ? server : null}
                container={target}
                onClose={() => setModalOpen(false)}
            />
        </section>
    );
}
