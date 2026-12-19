import { useForm } from '@inertiajs/react';
import { type FormEvent, useId } from 'react';
import { toast } from '../../lib/toast';
import { Button } from '../ui/button';
import { Input } from '../ui/input';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';
import { WorkspaceBadge } from './WorkspaceBadge';

export function CreateWorkspaceSheet({ open, onOpenChange }: { open: boolean; onOpenChange: (open: boolean) => void }) {
    const nameId = useId();
    const { data, setData, post, processing, reset, errors } = useForm({ name: '' });

    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (processing || !data.name.trim()) return;
        post('/workspaces', {
            onSuccess: () => {
                reset();
                onOpenChange(false);
            },
            onError: (messages) => toast.error(Object.values(messages)[0]),
        });
    };

    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent className="p-0 sm:data-[side=right]:w-[520px]">
                <SheetHeader className="px-8 py-6 pr-16">
                    <SheetTitle>New workspace</SheetTitle>
                    <SheetDescription>
                        Servers, projects, keys and providers belong to one workspace. A new one starts empty and
                        becomes your active workspace.
                    </SheetDescription>
                </SheetHeader>
                <form onSubmit={submit} className="flex min-h-0 flex-1 flex-col">
                    <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-8 py-7">
                        <div className="flex items-center gap-4 rounded-xl border border-border bg-muted/30 p-4">
                            <WorkspaceBadge name={data.name} id={0} className="size-14 rounded-xl text-xl" />
                            <div className="min-w-0">
                                <p className="truncate text-sm font-semibold">
                                    {data.name.trim() || 'Untitled workspace'}
                                </p>
                                <p className="text-xs text-muted-foreground">
                                    You will be the owner. Add a photo and invite people from its settings.
                                </p>
                            </div>
                        </div>
                        <div className="flex flex-col gap-1.5">
                            <label htmlFor={nameId} className="text-xs font-semibold">
                                Name
                            </label>
                            <Input
                                id={nameId}
                                value={data.name}
                                onChange={(event) => setData('name', event.target.value)}
                                placeholder="e.g. Client projects"
                                className="h-10 text-[13px]"
                                maxLength={80}
                                required
                                autoFocus
                            />
                            {errors.name && <p className="text-[13px] text-destructive">{errors.name}</p>}
                        </div>
                    </div>
                    <SheetFooter className="px-8 py-5">
                        <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
                            Cancel
                        </Button>
                        <Button type="submit" disabled={processing || !data.name.trim()} className="px-5">
                            {processing ? 'Creating…' : 'Create workspace'}
                        </Button>
                    </SheetFooter>
                </form>
            </SheetContent>
        </Sheet>
    );
}
