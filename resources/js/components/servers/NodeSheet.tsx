import { Loader2, Plus, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Button } from '../ui/button';
import { Input } from '../ui/input';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { StatusBadge } from '../ui/table';
import { labelChange, labelError, type NodeChange, type SwarmNode } from './swarmTypes';

interface LabelRow {
    key: string;
    value: string;
}

const AVAILABILITY: NodeChange['availability'][] = ['active', 'pause', 'drain'];

function toRows(labels: Record<string, string>): LabelRow[] {
    return Object.entries(labels)
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([key, value]) => ({ key, value }));
}

export function NodeSheet({
    node,
    lastManager,
    busy,
    onClose,
    onUpdate,
    onAsk,
}: {
    node: SwarmNode | null;
    /** The node is the cluster's only manager, so it cannot be demoted. */
    lastManager: boolean;
    busy: boolean;
    onClose: () => void;
    onUpdate: (node: SwarmNode, change: NodeChange) => void;
    onAsk: (kind: 'drain' | 'demote', node: SwarmNode) => void;
}) {
    const [rows, setRows] = useState<LabelRow[]>([]);
    const [draft, setDraft] = useState<LabelRow>({ key: '', value: '' });

    useEffect(() => {
        setRows(node ? toRows(node.labels) : []);
        setDraft({ key: '', value: '' });
    }, [node]);

    const addDraft = () => {
        const key = draft.key.trim();
        if (!key) return;
        setRows((current) => [...current.filter((row) => row.key !== key), { key, value: draft.value.trim() }]);
        setDraft({ key: '', value: '' });
    };

    const after = Object.fromEntries(rows.map((row) => [row.key, row.value]));
    const change = node ? labelChange(node.labels, after) : null;
    const rowErrors = rows.map((row) => labelError(row.key, row.value));
    const draftError = draft.key.trim() ? labelError(draft.key.trim(), draft.value.trim()) : null;
    const invalid = rowErrors.some(Boolean);

    return (
        <Sheet open={node !== null} onOpenChange={(open) => !open && onClose()}>
            <SheetContent side="right" className="w-full sm:data-[side=right]:max-w-[520px]">
                <SheetHeader>
                    <SheetTitle className="flex items-center gap-2 pr-8">
                        <span className="truncate">{node?.hostname || node?.id || 'Node'}</span>
                        {node && (
                            <StatusBadge tone={node.role === 'manager' ? 'info' : 'neutral'}>{node.role}</StatusBadge>
                        )}
                    </SheetTitle>
                    <SheetDescription>
                        Role, availability and the labels placement constraints match on.
                    </SheetDescription>
                </SheetHeader>

                {node && (
                    <div className="min-h-0 flex-1 space-y-6 overflow-y-auto px-6 py-5">
                        <section className="space-y-2">
                            <h3 className="text-xs font-medium text-foreground">Availability</h3>
                            <div className="flex gap-1.5">
                                {AVAILABILITY.map((value) => (
                                    <Button
                                        key={value}
                                        type="button"
                                        size="sm"
                                        variant={node.availability === value ? 'default' : 'outline'}
                                        disabled={busy || node.availability === value}
                                        onClick={() =>
                                            value === 'drain'
                                                ? onAsk('drain', node)
                                                : onUpdate(node, { availability: value })
                                        }
                                    >
                                        {value}
                                    </Button>
                                ))}
                            </div>
                        </section>

                        <section className="space-y-2">
                            <h3 className="text-xs font-medium text-foreground">Role</h3>
                            {node.role === 'worker' ? (
                                <Button
                                    type="button"
                                    size="sm"
                                    variant="outline"
                                    disabled={busy}
                                    onClick={() => onUpdate(node, { role: 'manager' })}
                                >
                                    Promote to manager
                                </Button>
                            ) : (
                                <div className="space-y-1.5">
                                    <Button
                                        type="button"
                                        size="sm"
                                        variant="outline"
                                        disabled={busy || lastManager}
                                        onClick={() => onAsk('demote', node)}
                                    >
                                        Demote to worker
                                    </Button>
                                    {lastManager && (
                                        <p className="text-xs text-muted-foreground">
                                            This is the cluster&apos;s last manager. Promote another node first.
                                        </p>
                                    )}
                                </div>
                            )}
                        </section>

                        <section className="space-y-2">
                            <h3 className="text-xs font-medium text-foreground">Labels</h3>
                            {rows.length === 0 && <p className="text-xs text-muted-foreground">No labels.</p>}
                            <ul className="space-y-1.5">
                                {rows.map((row, index) => (
                                    <li key={row.key} className="space-y-1">
                                        <div className="flex items-center gap-1.5">
                                            <code className="min-w-0 flex-1 truncate rounded-md border border-border bg-background px-2 py-1.5 font-mono text-[11px]">
                                                {row.key}
                                            </code>
                                            <Input
                                                value={row.value}
                                                aria-label={`Value of ${row.key}`}
                                                className="h-8 flex-1 font-mono text-xs"
                                                onChange={(event) =>
                                                    setRows((current) =>
                                                        current.map((entry, at) =>
                                                            at === index
                                                                ? { ...entry, value: event.target.value }
                                                                : entry,
                                                        ),
                                                    )
                                                }
                                            />
                                            <Button
                                                type="button"
                                                size="icon-xs"
                                                variant="ghost"
                                                aria-label={`Remove label ${row.key}`}
                                                onClick={() =>
                                                    setRows((current) => current.filter((_, at) => at !== index))
                                                }
                                            >
                                                <X className="size-3" />
                                            </Button>
                                        </div>
                                        {rowErrors[index] && (
                                            <p className="text-xs text-destructive">{rowErrors[index]}</p>
                                        )}
                                    </li>
                                ))}
                            </ul>
                            <div className="flex items-center gap-1.5">
                                <Input
                                    value={draft.key}
                                    placeholder="openoxide.edge"
                                    aria-label="New label key"
                                    className="h-8 flex-1 font-mono text-xs"
                                    onChange={(event) => setDraft({ ...draft, key: event.target.value })}
                                />
                                <Input
                                    value={draft.value}
                                    placeholder="true"
                                    aria-label="New label value"
                                    className="h-8 flex-1 font-mono text-xs"
                                    onChange={(event) => setDraft({ ...draft, value: event.target.value })}
                                    onKeyDown={(event) => event.key === 'Enter' && !draftError && addDraft()}
                                />
                                <Button
                                    type="button"
                                    size="icon-xs"
                                    variant="outline"
                                    aria-label="Add label"
                                    disabled={!draft.key.trim() || Boolean(draftError)}
                                    onClick={addDraft}
                                >
                                    <Plus className="size-3" />
                                </Button>
                            </div>
                            {draftError && <p className="text-xs text-destructive">{draftError}</p>}
                            <div className="flex justify-end pt-1">
                                <Button
                                    type="button"
                                    size="sm"
                                    disabled={busy || !change || invalid}
                                    onClick={() => change && onUpdate(node, change)}
                                >
                                    {busy && <Loader2 className="size-3.5 animate-spin" />}
                                    Save labels
                                </Button>
                            </div>
                        </section>
                    </div>
                )}
            </SheetContent>
        </Sheet>
    );
}
