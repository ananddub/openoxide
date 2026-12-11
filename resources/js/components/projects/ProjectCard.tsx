import { Link } from '@inertiajs/react';
import { Folder } from 'lucide-react';
import { cn } from '../../lib/utils';
import { CARD_SURFACE, CardBody, CardFooter, CardHeader, CardMenu } from '../ListKit';
import { ServiceIcon, type ServiceIconSource } from '../shared/ServiceIcon';
import { TagBadge } from '../shared/TagBadge';
import type { TagItem } from '../shared/TagSelector';

export interface ProjectServiceSummary extends ServiceIconSource {
    id: number;
    name: string;
    status: 'idle' | 'building' | 'running' | 'failed' | 'stopped';
}

export interface ProjectCardItem {
    id: number;
    name: string;
    slug: string;
    description?: string | null;
    created_at: string;
    updated_at?: string;
    service_summaries?: ProjectServiceSummary[];
    tags?: TagItem[];
}

const STACK_LIMIT = 4;
const STACK_CIRCLE = 'relative flex size-6 shrink-0 items-center justify-center rounded-full bg-muted ring-2 ring-card';

const serviceSummary = ({ name, status }: ProjectServiceSummary) => `${name}: ${status}`;

function ServiceStack({ href, services }: { href: string; services: ProjectServiceSummary[] }) {
    const shown = services.length > STACK_LIMIT ? services.slice(0, STACK_LIMIT - 1) : services;
    const hidden = services.slice(shown.length);

    return (
        <Link
            href={href}
            tabIndex={-1}
            aria-label={services.map(serviceSummary).join(', ')}
            className="pointer-events-auto flex shrink-0 -space-x-1.5"
        >
            {shown.map((service) => (
                <span key={service.id} title={serviceSummary(service)} className={STACK_CIRCLE}>
                    <ServiceIcon service={service} className="size-3.5" />
                </span>
            ))}
            {hidden.length > 0 && (
                <span
                    title={hidden.map(serviceSummary).join('\n')}
                    className={cn(STACK_CIRCLE, 'font-mono text-[9px] font-semibold text-muted-foreground')}
                >
                    +{hidden.length}
                </span>
            )}
        </Link>
    );
}

export function ProjectCard({
    project,
    onEdit,
    onDelete,
}: {
    project: ProjectCardItem;
    onEdit: () => void;
    onDelete: () => void;
}) {
    const subtitle = project.description?.trim() || project.slug;
    const href = `/projects/${project.id}`;
    const services = project.service_summaries ?? [];

    return (
        <div className={CARD_SURFACE}>
            <Link
                href={href}
                className="absolute inset-0 rounded-xl focus-visible:ring-2 focus-visible:ring-ring/40 focus-visible:outline-none"
                aria-label={`Open ${project.name}`}
            />

            <div className="pointer-events-none relative flex flex-1 flex-col">
                <CardHeader
                    icon={
                        <div className="flex size-9 shrink-0 items-center justify-center rounded-full border bg-background text-foreground">
                            <Folder className="size-4 text-muted-foreground" />
                        </div>
                    }
                    title={<span title={project.name}>{project.name}</span>}
                    subtitle={<span title={subtitle}>{subtitle}</span>}
                >
                    <CardMenu
                        label={project.name}
                        onEdit={onEdit}
                        onDelete={onDelete}
                        className="pointer-events-auto"
                    />
                </CardHeader>

                <CardBody className="flex flex-col justify-end gap-2">
                    {project.tags && project.tags.length > 0 && (
                        <div className="flex min-w-0 flex-nowrap gap-1.5 overflow-hidden [&>*]:shrink-0">
                            {project.tags.map((tag) => (
                                <TagBadge
                                    key={tag.id}
                                    name={tag.name}
                                    color={tag.color}
                                    className="px-1.5 py-0 text-[10px]"
                                />
                            ))}
                        </div>
                    )}
                    {services.length > 0 && <ServiceStack href={href} services={services} />}
                </CardBody>

                <CardFooter at={project.updated_at ?? project.created_at}>
                    <span>
                        {services.length === 0
                            ? 'No services yet'
                            : `${services.length} ${services.length === 1 ? 'service' : 'services'}`}
                    </span>
                </CardFooter>
            </div>
        </div>
    );
}
