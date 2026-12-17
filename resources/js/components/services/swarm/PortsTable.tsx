import { AddRow, EmptyNote, NumberStepper, OptionSelect, RemoveButton, RowError } from './fields';
import type { EndpointPort } from './types';

interface PortsTableProps {
    value: EndpointPort[];
    onChange: (value: EndpointPort[]) => void;
    /** dnsrr cannot publish through the ingress mesh, so only `host` is offered. */
    hostOnly?: boolean;
}

export function PortsTable({ value, onChange, hostOnly = false }: PortsTableProps) {
    const replace = (index: number, patch: Partial<EndpointPort>) =>
        onChange(value.map((port, i) => (i === index ? { ...port, ...patch } : port)));

    return (
        <div className="flex flex-col gap-2">
            {value.length === 0 && (
                <EmptyNote>
                    No published ports. Add one for non-HTTP traffic such as a database or game server; web traffic goes
                    through Traefik.
                </EmptyNote>
            )}
            {value.length > 0 && (
                <div className="grid grid-cols-[5rem_minmax(0,1.4fr)_minmax(0,1.4fr)_6.5rem_2rem] gap-2 text-[11px] font-medium text-muted-foreground">
                    <span>Protocol</span>
                    <span>Container port</span>
                    <span>Node port</span>
                    <span>Mode</span>
                    <span />
                </div>
            )}
            {value.map((port, index) => (
                <div key={index} className="flex flex-col gap-1">
                    <div className="grid grid-cols-[5rem_minmax(0,1.4fr)_minmax(0,1.4fr)_6.5rem_2rem] items-center gap-2">
                        <OptionSelect
                            label={`Protocol ${index + 1}`}
                            value={port.Protocol ?? 'tcp'}
                            options={['tcp', 'udp', 'sctp']}
                            onChange={(Protocol) => replace(index, { Protocol })}
                        />
                        <NumberStepper
                            label={`Target port ${index + 1}`}
                            min={1}
                            max={65535}
                            value={port.TargetPort || undefined}
                            placeholder="8080"
                            onChange={(TargetPort) => replace(index, { TargetPort: TargetPort ?? 0 })}
                        />
                        <NumberStepper
                            label={`Published port ${index + 1}`}
                            min={1}
                            max={65535}
                            value={port.PublishedPort}
                            placeholder="auto"
                            onChange={(PublishedPort) => replace(index, { PublishedPort })}
                        />
                        <OptionSelect
                            label={`Publish mode ${index + 1}`}
                            value={hostOnly ? 'host' : (port.PublishMode ?? 'ingress')}
                            options={hostOnly ? ['host'] : ['ingress', 'host']}
                            onChange={(PublishMode) => replace(index, { PublishMode })}
                        />
                        <RemoveButton
                            label="Remove port"
                            onClick={() => onChange(value.filter((_, i) => i !== index))}
                        />
                    </div>
                    {['TargetPort', 'PublishedPort', 'PublishMode', 'Protocol'].map((name) => (
                        <RowError key={name} path={`endpoint_spec.Ports[${index}].${name}`} />
                    ))}
                </div>
            ))}
            <AddRow
                label="Add port"
                onAdd={() =>
                    onChange([
                        ...value,
                        {
                            Protocol: 'tcp',
                            TargetPort: 0,
                            PublishMode: hostOnly ? 'host' : 'ingress',
                        },
                    ])
                }
            />
        </div>
    );
}
