import { Head, router, useForm } from '@inertiajs/react';
import { Pencil, Plus, Trash2 } from 'lucide-react';
import { type FormEvent, useId, useMemo, useState } from 'react';
import { toast } from '../lib/toast';
import {
    ConfirmDialog,
    ListRegion,
    SectionHeader,
    Toolbar,
    ToolbarSearch,
    ViewGrid,
    ViewToggle,
} from '../components/ListKit';
import { WizardField } from '../components/shared/StepTimeline';
import { TagColorPicker } from '../components/shared/TagColorPicker';
import { Input } from '../components/ui/input';
import { Button } from '../components/ui/button';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../components/ui/sheet';
import { DataTable, PaginationFooter, Th, Tr, Td, usePagination, RowActions, RowAction } from '../components/ui/table';

interface TagItem {
    id: number;
    name: string;
    color: string;
    description?: string | null;
}

function TagBadge({ name, color = '#3b82f6', className = '' }: { name: string; color?: string; className?: string }) {
    return (
        <span
            className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-0.5 text-xs font-medium ${className}`}
            style={{
                backgroundColor: `${color}18`,
                borderColor: `${color}40`,
                color,
            }}
        >
            <span className="size-1.5 shrink-0 rounded-full" style={{ backgroundColor: color }} />
            <span>{name}</span>
        </span>
    );
}

export default function Tags({ tags }: { tags: TagItem[] }) {
    const [search, setSearch] = useState('');
    const [view, setView] = useState<'grid' | 'list'>('grid');
    const [sheetOpen, setSheetOpen] = useState(false);
    const [editing, setEditing] = useState<TagItem | null>(null);
    const [deleteTarget, setDeleteTarget] = useState<TagItem | null>(null);

    const nameId = useId();
    const { data, setData, post, patch, processing, clearErrors, transform } = useForm({
        name: '',
        color: '#3b82f6',
        description: null as string | null,
    });

    const filtered = useMemo(() => {
        const q = search.trim().toLowerCase();
        if (!q) return tags;
        return tags.filter((t) => t.name.toLowerCase().includes(q));
    }, [tags, search]);

    const pagination = usePagination(filtered, 'tags');

    const openTag = (tag: TagItem | null = null) => {
        setEditing(tag);
        clearErrors();
        setData({
            name: tag?.name ?? '',
            color: tag?.color || '#3b82f6',
            description: tag?.description ?? null,
        });
        setSheetOpen(true);
    };

    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (processing || !data.name.trim()) return;
        transform((values) => ({ ...values, name: values.name.trim() }));

        const options = {
            onSuccess: () => setSheetOpen(false),
            onError: (errors: Record<string, string>) => toast.error(Object.values(errors)[0]),
        };

        if (editing) patch(`/tags/${editing.id}`, options);
        else post('/tags', options);
    };

    const confirmDelete = () => {
        if (!deleteTarget) return;
        router.delete(`/tags/${deleteTarget.id}`, {
            onFinish: () => setDeleteTarget(null),
        });
    };

    return (
        <>
            <Head title="Tags" />
            <SectionHeader
                title="Tags"
                description="Color-coded labels for organizing projects and resources."
                action={
                    <Button onClick={() => openTag()} className="h-9 gap-1.5">
                        <Plus className="size-3.5" />
                        New Tag
                    </Button>
                }
            />

            <Toolbar action={<ViewToggle view={view} onChange={setView} />}>
                <ToolbarSearch value={search} onChange={setSearch} placeholder="Search tags..." />
            </Toolbar>

            <ListRegion>
                {filtered.length === 0 ? (
                    <div className="rounded-xl border border-dashed border-border p-12 text-center text-sm text-muted-foreground">
                        {tags.length === 0
                            ? 'No tags yet. Click "New Tag" to create one.'
                            : 'No tags match your search.'}
                    </div>
                ) : view === 'grid' ? (
                    <ViewGrid>
                        {filtered.map((tag) => {
                            const color = tag.color || '#3b82f6';
                            return (
                                <div
                                    key={tag.id}
                                    className="group flex min-h-[88px] flex-col justify-between gap-3 rounded-lg border bg-card p-4 transition-colors hover:bg-accent/30"
                                >
                                    <div className="flex min-w-0 items-start gap-3">
                                        <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-foreground/[0.05]">
                                            <span
                                                aria-hidden
                                                className="size-3.5 rounded-full"
                                                style={{ backgroundColor: color }}
                                            />
                                        </div>
                                        <div className="min-w-0 flex-1">
                                            <p className="truncate text-sm font-medium text-foreground">{tag.name}</p>
                                            <p className="mt-0.5 truncate font-mono text-[11px] text-muted-foreground">
                                                {color}
                                            </p>
                                        </div>
                                    </div>
                                    <div className="flex items-center justify-between gap-2">
                                        <TagBadge name={tag.name} color={color} />
                                        <div className="flex shrink-0 items-center gap-1">
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="icon"
                                                onClick={() => openTag(tag)}
                                                title="Edit tag"
                                                className="size-7 rounded-md text-muted-foreground hover:text-foreground"
                                            >
                                                <Pencil className="size-3.5" />
                                            </Button>
                                            <Button
                                                type="button"
                                                variant="ghost"
                                                size="icon"
                                                onClick={() => setDeleteTarget(tag)}
                                                title="Delete tag"
                                                className="size-7 rounded-md text-muted-foreground hover:text-destructive"
                                            >
                                                <Trash2 className="size-3.5" />
                                            </Button>
                                        </div>
                                    </div>
                                </div>
                            );
                        })}
                    </ViewGrid>
                ) : (
                    <DataTable
                        storageKey="tags"
                        head={
                            <>
                                <Th first>Tag</Th>
                                <Th className="max-md:hidden">Description</Th>
                                <Th width={130}>Color</Th>
                                <Th align="right" width={100}>
                                    Actions
                                </Th>
                            </>
                        }
                        footer={<PaginationFooter pagination={pagination} noun="tag" />}
                    >
                        {pagination.paged.map((tag) => {
                            const color = tag.color || '#3b82f6';
                            return (
                                <Tr key={tag.id} onClick={() => openTag(tag)}>
                                    <Td first>
                                        <TagBadge name={tag.name} color={color} />
                                    </Td>
                                    <Td muted className="max-md:hidden">
                                        {tag.description || '—'}
                                    </Td>
                                    <Td mono muted>
                                        <span
                                            aria-hidden
                                            className="size-3 shrink-0 rounded-full"
                                            style={{ backgroundColor: color }}
                                        />
                                        {color}
                                    </Td>
                                    <Td align="right">
                                        <RowActions>
                                            <RowAction label="Edit tag" onClick={() => openTag(tag)}>
                                                <Pencil className="size-3.5" />
                                            </RowAction>
                                            <RowAction label="Delete tag" danger onClick={() => setDeleteTarget(tag)}>
                                                <Trash2 className="size-3.5" />
                                            </RowAction>
                                        </RowActions>
                                    </Td>
                                </Tr>
                            );
                        })}
                    </DataTable>
                )}
            </ListRegion>

            <Sheet open={sheetOpen} onOpenChange={setSheetOpen}>
                <SheetContent className="p-0 sm:data-[side=right]:w-[430px]">
                    <SheetHeader>
                        <SheetTitle>{editing ? 'Edit Tag' : 'New Tag'}</SheetTitle>
                        <SheetDescription>
                            {editing
                                ? 'Rename this label or change its badge color.'
                                : 'Color-coded label for organizing projects and resources.'}
                        </SheetDescription>
                    </SheetHeader>

                    <form onSubmit={submit} className="flex min-h-0 flex-1 flex-col">
                        <div className="flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto px-6 py-6">
                            <div className="flex justify-center rounded-xl bg-secondary/40 px-4 py-6">
                                <span
                                    className="inline-flex h-5 w-fit shrink-0 items-center justify-center gap-1.5 overflow-hidden rounded-md px-4 py-2 text-[15px] font-semibold whitespace-nowrap transition-all"
                                    style={{
                                        backgroundColor: `color-mix(in srgb, ${data.color} 12.55%, transparent)`,
                                        color: data.color,
                                    }}
                                >
                                    <span
                                        className="size-3 shrink-0 rounded-full"
                                        style={{ backgroundColor: data.color }}
                                    />
                                    <span>{data.name.trim() || 'New tag'}</span>
                                </span>
                            </div>

                            <WizardField label="Name" htmlFor={nameId} required>
                                <Input
                                    id={nameId}
                                    placeholder="e.g. Production"
                                    value={data.name}
                                    onChange={(event) => setData('name', event.target.value)}
                                    className="text-xs"
                                    required
                                    autoFocus
                                />
                            </WizardField>

                            <WizardField label="Color" hint="Used for the badge across projects and resources.">
                                <TagColorPicker color={data.color} onChange={(color) => setData('color', color)} />
                            </WizardField>
                        </div>

                        <SheetFooter>
                            <Button type="submit" disabled={processing} className="h-10 gap-1.5 px-5">
                                {processing ? 'Saving…' : 'Save'}
                            </Button>
                        </SheetFooter>
                    </form>
                </SheetContent>
            </Sheet>

            <ConfirmDialog
                open={!!deleteTarget}
                onClose={() => setDeleteTarget(null)}
                onConfirm={confirmDelete}
                title="Delete Tag"
                description={`Are you sure you want to delete "${deleteTarget?.name}"?`}
            />
        </>
    );
}
