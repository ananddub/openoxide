import { Head, router, useForm } from '@inertiajs/react';
import { Folder, Loader2, Pencil, Plus, Trash2 } from 'lucide-react';
import { type FormEvent, useMemo, useState } from 'react';
import { DataTable, TableFooter, Td, Th, Tr, usePagination } from '../components/ui/table';
import {
    ConfirmDialog,
    ListRegion,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    ViewGrid,
    ViewToggle,
    FilterMenu,
    ClearFilters,
} from '../components/ListKit';
import { ProjectCard, type ProjectServiceSummary } from '../components/projects/ProjectCard';
import { TagBadge } from '../components/shared/TagBadge';
import { TagSelector, type TagItem } from '../components/shared/TagSelector';
import { Button } from '../components/ui/button';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { RowActions, RowAction } from '../components/ui/table';

interface Project {
    id: number;
    name: string;
    slug: string;
    description?: string | null;
    created_at: string;
    services_count?: number;
    environments_count?: number;
    service_summaries?: ProjectServiceSummary[];
    updated_at?: string;
    tags?: TagItem[];
}

export default function Projects({ projects, tags }: { projects: Project[]; tags: TagItem[] }) {
    const [search, setSearch] = useState('');
    const [serviceFilter, setServiceFilter] = useState('all');
    const [selectedFilterTags, setSelectedFilterTags] = useState<string[]>([]);
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [createOpen, setCreateOpen] = useState(false);
    const [editing, setEditing] = useState<Project | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<Project | null>(null);

    const { data, setData, post, patch, processing, reset, errors } = useForm({
        name: '',
        description: '',
        tag_names: [] as string[],
    });

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        return projects.filter((p) => {
            if (serviceFilter !== 'all' && !p.services_count !== (serviceFilter === 'empty')) return false;
            if (q) {
                const matchesSearch =
                    p.name.toLowerCase().includes(q) ||
                    p.slug.toLowerCase().includes(q) ||
                    (p.description ?? '').toLowerCase().includes(q);
                if (!matchesSearch) return false;
            }
            if (selectedFilterTags.length > 0) {
                const projectTagNames = (p.tags ?? []).map((t) => t.name.toLowerCase());
                const matchesAllTags = selectedFilterTags.every((st) => projectTagNames.includes(st.toLowerCase()));
                if (!matchesAllTags) return false;
            }
            return true;
        });
    }, [projects, search, selectedFilterTags, serviceFilter]);

    const pagination = usePagination(filtered, 'projects');

    const openCreate = () => {
        setEditing(null);
        reset();
        setData({
            name: '',
            description: '',
            tag_names: [],
        });
        setCreateOpen(true);
    };

    const openEdit = (project: Project) => {
        setEditing(project);
        setData({
            name: project.name,
            description: project.description ?? '',
            tag_names: (project.tags ?? []).map((t) => t.name.toLowerCase()),
        });
        setCreateOpen(true);
    };

    const submit = (e: FormEvent) => {
        e.preventDefault();
        if (editing) {
            patch(`/projects/${editing.id}`, {
                onSuccess: () => {
                    reset();
                    setEditing(null);
                    setCreateOpen(false);
                },
            });
        } else {
            post('/projects', {
                onSuccess: () => {
                    reset();
                    setCreateOpen(false);
                },
            });
        }
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        router.delete(`/projects/${deleteTarget.id}`, {
            onFinish: () => setDeleteTarget(null),
        });
    };

    return (
        <>
            <Head title="Projects" />
            <SectionHeader
                title="Projects"
                description="Group your applications, compose stacks, and databases under one workspace."
                action={
                    <Button onClick={openCreate} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        New Project
                    </Button>
                }
            />

            <Toolbar
                action={
                    <div className="flex items-center gap-2">
                        <TagSelector
                            availableTags={tags}
                            selectedTags={selectedFilterTags}
                            onTagsChange={setSelectedFilterTags}
                            placeholder="Tags"
                            variant="filter"
                            allowCreate={false}
                        />
                        <ViewToggle view={view} onChange={setView} />
                    </div>
                }
            >
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search Projects" />
                <FilterMenu
                    title="Services"
                    value={serviceFilter}
                    onChange={setServiceFilter}
                    options={[
                        { value: 'all', label: 'All projects' },
                        { value: 'used', label: 'With services' },
                        { value: 'empty', label: 'Empty' },
                    ]}
                />
                {(search || serviceFilter !== 'all' || selectedFilterTags.length > 0) && (
                    <ClearFilters
                        onClick={() => {
                            setSearch('');
                            setServiceFilter('all');
                            setSelectedFilterTags([]);
                        }}
                    />
                )}
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-border p-12 text-center text-sm text-muted-foreground">
                        {projects.length === 0
                            ? 'No projects yet. Click "New Project" to create one.'
                            : 'No projects match your filters.'}
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((project) => (
                            <ProjectCard
                                key={project.id}
                                project={project}
                                onEdit={() => openEdit(project)}
                                onDelete={() => setDeleteTarget(project)}
                            />
                        ))}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="projects"
                        head={
                            <>
                                <Th first>Project</Th>
                                <Th className="max-md:hidden">Tags</Th>
                                <Th align="right">Services</Th>
                                <Th align="right" width={96}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={
                            <TableFooter
                                page={pagination.page}
                                pageSize={pagination.pageSize}
                                total={pagination.total}
                                totalPages={pagination.totalPages}
                                onPageChange={pagination.setPage}
                                onPageSizeChange={pagination.setPageSize}
                                itemLabel={pagination.total === 1 ? 'project' : 'projects'}
                            />
                        }
                    >
                        {pagination.paged.map((project) => (
                            <Tr key={project.id} onClick={() => router.visit(`/projects/${project.id}`)}>
                                <Td first>
                                    <div className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05] text-foreground">
                                        <Folder className="size-4" />
                                    </div>
                                    <div className="min-w-0">
                                        <p className="truncate font-medium">{project.name}</p>
                                        <p className="truncate text-xs text-muted-foreground">
                                            {project.description || project.slug}
                                        </p>
                                    </div>
                                </Td>
                                <Td className="max-md:hidden">
                                    {(project.tags ?? []).map((tag) => (
                                        <TagBadge
                                            key={tag.id}
                                            name={tag.name}
                                            color={tag.color}
                                            className="px-2 py-0.5 text-[11px]"
                                        />
                                    ))}
                                </Td>
                                <Td align="right" mono muted>
                                    {project.services_count ?? 0}
                                </Td>
                                <Td align="right">
                                    <RowActions>
                                        <RowAction label="Edit project" onClick={() => openEdit(project)}>
                                            <Pencil className="size-3.5" />
                                        </RowAction>
                                        <RowAction label="Delete" danger onClick={() => setDeleteTarget(project)}>
                                            <Trash2 className="size-3.5" />
                                        </RowAction>
                                    </RowActions>
                                </Td>
                            </Tr>
                        ))}
                    </DataTable>
                )}
            </ListRegion>

            <Sheet
                open={createOpen}
                onOpenChange={(open) => {
                    setCreateOpen(open);
                    if (!open) {
                        reset();
                        setEditing(null);
                    }
                }}
            >
                <SheetContent side="right">
                    <SheetHeader>
                        <SheetTitle>{editing ? 'Edit Project' : 'New Project'}</SheetTitle>
                        <SheetDescription>
                            {editing
                                ? 'Update your project name, description, and tags.'
                                : 'Give the project a name, describe it, and tag it so it stays findable.'}
                        </SheetDescription>
                    </SheetHeader>

                    <form id="create-project-form" onSubmit={submit} className="flex min-h-0 flex-1 flex-col">
                        <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto px-6 py-6">
                            <div className="flex flex-col gap-1.5">
                                <label htmlFor="project-name" className="text-xs font-semibold text-foreground">
                                    Name
                                </label>
                                <input
                                    id="project-name"
                                    type="text"
                                    placeholder="Vandelay Industries"
                                    value={data.name}
                                    onChange={(e) => setData('name', e.target.value)}
                                    disabled={processing}
                                    className="h-9 w-full rounded-md border border-input bg-card px-3 text-sm text-foreground focus:border-ring focus:outline-none"
                                    required
                                    autoFocus
                                />
                                {errors.name && <p className="mt-1 text-xs text-danger">{errors.name}</p>}
                            </div>

                            <div className="flex flex-col gap-1.5">
                                <label htmlFor="project-description" className="text-xs font-semibold text-foreground">
                                    Description
                                </label>
                                <textarea
                                    id="project-description"
                                    rows={3}
                                    placeholder="Description about your project..."
                                    value={data.description}
                                    onChange={(e) => setData('description', e.target.value)}
                                    disabled={processing}
                                    className="min-h-0 w-full resize-none rounded-md border border-input bg-card p-2.5 text-sm text-foreground focus:border-ring focus:outline-none"
                                />
                            </div>

                            <div className="flex flex-col gap-1.5">
                                <label className="text-xs font-semibold text-foreground">Tags</label>
                                <TagSelector
                                    availableTags={tags}
                                    selectedTags={data.tag_names}
                                    onTagsChange={(next) => setData('tag_names', next)}
                                    placeholder="Select tags..."
                                    disabled={processing}
                                />
                            </div>
                        </div>

                        <SheetFooter>
                            <Button
                                type="submit"
                                form="create-project-form"
                                disabled={processing || !data.name.trim()}
                                className="h-9 cursor-pointer gap-2 bg-primary px-4 text-xs font-bold text-primary-foreground shadow-xs hover:bg-primary/90"
                            >
                                {processing ? (
                                    <>
                                        <Loader2 className="size-4 animate-spin" />
                                        <span>{editing ? 'Saving...' : 'Creating...'}</span>
                                    </>
                                ) : (
                                    <span>{editing ? 'Save Changes' : 'Create'}</span>
                                )}
                            </Button>
                        </SheetFooter>
                    </form>
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                title="Delete Project"
                description={
                    deleteTarget
                        ? `Delete project "${deleteTarget.name}"? All associated services and deployments will be deleted.`
                        : ''
                }
                confirmLabel="Delete"
                onConfirm={confirmDelete}
            />
        </>
    );
}
