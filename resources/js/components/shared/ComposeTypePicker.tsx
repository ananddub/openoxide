import { Layers } from 'lucide-react';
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
        </WizardField>
    );
}
