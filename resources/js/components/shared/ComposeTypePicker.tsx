import { Info, Layers } from 'lucide-react';
import { DockerIcon } from '../icons/BrandLogos';
import { SearchSelect } from '../ui/search-select';
import { WizardField } from './StepTimeline';

const COMPOSE_TYPES = [
    { value: 'DOCKER-COMPOSE', label: 'Docker Compose', icon: <DockerIcon className="size-4 shrink-0" /> },
    {
        value: 'STACK',
        label: 'Docker Stack (Swarm)',
        icon: <Layers className="size-4 shrink-0 text-muted-foreground" />,
    },
];

export function ComposeTypePicker({ value, onChange }: { value: string; onChange: (value: string) => void }) {
    return (
        <WizardField label="Compose type">
            <SearchSelect aria-label="Compose type" value={value} onValueChange={onChange} options={COMPOSE_TYPES} />
            {value === 'STACK' && (
                <p
                    role="status"
                    className="flex items-start gap-2 rounded-lg border border-warning-border bg-warning-bg px-3 py-2 text-[13px] leading-snug text-foreground"
                >
                    <Info className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                    Stack deploys are not supported yet — this service still deploys with docker compose up.
                </p>
            )}
        </WizardField>
    );
}
