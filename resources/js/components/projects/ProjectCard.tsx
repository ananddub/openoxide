import { Link } from '@inertiajs/react';
import { Folder, Pencil, Trash2 } from 'lucide-react';
import { formatWhen, fullDate } from '../../lib/deployment-format';
import { cn } from '../../lib/utils';
import { ServiceIcon, type ServiceIconSource } from '../shared/ServiceIcon';
import { TagBadge } from '../shared/TagBadge';
import type { TagItem } from '../shared/TagSelector';
import { Button } from '../ui/button';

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
        <div className="group relative flex w-full flex-col rounded-xl border border-border bg-card transition-colors hover:border-foreground/20 hover:bg-accent/40">
            <Link
                href={href}
                className="absolute inset-0 rounded-xl focus-visible:ring-2 focus-visible:ring-ring/40 focus-visible:outline-none"
                aria-label={`Open ${project.name}`}
            />

            <div className="pointer-events-none relative flex flex-1 flex-col gap-3 p-4">
                <div className="flex items-start justify-between gap-2.5">
                    <div className="flex min-w-0 flex-1 items-center gap-3">
                        <div className="flex size-9 shrink-0 items-center justify-center rounded-full border bg-background text-foreground">
                            <Folder className="size-4 text-muted-foreground" />
                        </div>
                        <div className="flex min-w-0 flex-col">
                            <h3 title={project.name} className="truncate text-sm font-semibold text-foreground">
                                {project.name}
                            </h3>
                            <span title={subtitle} className="mt-0.5 truncate text-xs text-muted-foreground">
                                {subtitle}
                            </span>
                        </div>
                    </div>
                    <div className="pointer-events-auto flex shrink-0 items-center gap-1">
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            onClick={onEdit}
                            className="size-7 text-muted-foreground hover:text-foreground"
                            title="Edit project"
                            aria-label={`Edit ${project.name}`}
                        >
                            <Pencil className="size-3.5" />
                        </Button>
                        <Button
                            type="button"
                            variant="ghost"
                            size="icon"
                            onClick={onDelete}
                            className="size-7 text-muted-foreground hover:text-danger"
                            title="Delete project"
                            aria-label={`Delete ${project.name}`}
                        >
                            <Trash2 className="size-3.5" />
                        </Button>
                    </div>
                </div>

                {project.tags && project.tags.length > 0 && (
                    <div className="flex flex-wrap gap-1.5">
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

                <div className="mt-auto flex h-6 items-center gap-3">
                    {services.length > 0 ? (
                        <ServiceStack href={href} services={services} />
                    ) : (
                        <span className="text-xs text-muted-foreground">No services yet</span>
                    )}
                    <time
                        dateTime={project.created_at}
                        title={`Created ${fullDate(project.created_at)}`}
                        className="pointer-events-auto ml-auto shrink-0 text-xs text-muted-foreground"
                    >
                        {formatWhen(project.created_at)}
                    </time>
                </div>
            </div>
        </div>
    );
}
