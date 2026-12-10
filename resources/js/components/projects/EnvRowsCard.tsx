import { Copy, Download, Eye, EyeOff, FileDown, KeyRound, Plus, Trash2, X } from 'lucide-react';
import { useState } from 'react';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { Button } from '../ui/button';
import { copyText } from '../../lib/clipboard';

export type EnvRow = { key: string; value: string };

/** Parse a KEY=VALUE blob into rows — comments and blank lines dropped. */
export function parseEnv(text: string): EnvRow[] {
    const rows: EnvRow[] = [];
    for (const rawLine of text.split(/\r?\n/)) {
        const line = rawLine.trim();
        if (!line || line.startsWith('#') || line.startsWith(';')) continue;
        const eq = line.indexOf('=');
        if (eq === -1) continue;
        const key = line
            .slice(0, eq)
            .replace(/^export\s+/, '')
            .trim();
        if (!key) continue;
        let value = line.slice(eq + 1).trim();
        if (
            value.length >= 2 &&
            ((value.startsWith('"') && value.endsWith('"')) || (value.startsWith("'") && value.endsWith("'")))
        ) {
            value = value.slice(1, -1);
        }
        rows.push({ key, value });
    }
    return rows;
}

export const serializeEnv = (rows: EnvRow[]): string =>
    rows
        .filter((r) => r.key.trim())
        .map((r) => `${r.key.trim()}=${r.value}`)
        .join('\n');

export function EnvRowsCard({
    rows,
    onRowsChange,
    fileName,
    isModified = false,
    flat = false,
}: {
    rows: EnvRow[];
    onRowsChange: (updater: (prev: EnvRow[]) => EnvRow[]) => void;
    fileName: string;
    isModified?: boolean;
    /** Render without its own border/radius when nested in a card. */
    flat?: boolean;
}) {
    const [showValues, setShowValues] = useState(false);
    const [revealed, setRevealed] = useState<ReadonlySet<number>>(new Set());
    const [importOpen, setImportOpen] = useState(false);
    const [importText, setImportText] = useState('');

    const setAt = (i: number, patch: Partial<EnvRow>) =>
        onRowsChange((prev) => prev.map((r, idx) => (idx === i ? { ...r, ...patch } : r)));

    const removeAt = (i: number) => {
        onRowsChange((prev) => prev.filter((_, idx) => idx !== i));
        // Reveal state is by position, so shift it or a neighbouring secret gets unmasked.
        setRevealed((prev) => new Set([...prev].filter((idx) => idx !== i).map((idx) => (idx > i ? idx - 1 : idx))));
    };

    const toggleAll = () => {
        setShowValues((v) => !v);
        setRevealed(new Set());
    };

    const toggleAt = (i: number) =>
        setRevealed((prev) => {
            const next = new Set(prev);
            if (!next.delete(i)) next.add(i);
            return next;
        });

    const addRow = () => onRowsChange((prev) => [...prev, { key: '', value: '' }]);

    const handleImport = () => {
        const incoming = parseEnv(importText);
        if (incoming.length === 0) {
            toast.error('No KEY=VALUE lines found in the pasted text');
            return;
        }
        onRowsChange((prev) => {
            const next = [...prev];
            for (const { key, value } of incoming) {
                const at = next.findIndex((r) => r.key === key);
                if (at === -1) next.push({ key, value });
                else next[at] = { key, value };
            }
            return next;
        });
        setImportOpen(false);
        setImportText('');
        toast.success(`Imported ${incoming.length} variable${incoming.length === 1 ? '' : 's'}`);
    };

    const handleExportFile = () => {
        const blob = new Blob([`${serializeEnv(rows)}\n`], {
            type: 'text/plain;charset=utf-8',
        });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = fileName;
        document.body.appendChild(a);
        a.click();
        a.remove();
        URL.revokeObjectURL(url);
        toast.success(`Downloaded ${fileName}`);
    };

    const handleExportCopy = async () => {
        if (await copyText(serializeEnv(rows))) toast.success('Copied to clipboard');
    };

    return (
        <div
            className={cn(
                'flex min-h-0 flex-1 flex-col overflow-hidden bg-card',
                flat ? '' : 'rounded-xl border border-border',
            )}
        >
            <div className="flex shrink-0 items-center justify-between gap-3 border-b border-border bg-muted/40 px-3 py-2">
                <div className="flex min-w-0 items-center gap-2">
                    <KeyRound className="size-3.5 shrink-0 text-muted-foreground/70" />
                    <span className="truncate font-mono text-[10px] font-medium tracking-wider text-muted-foreground uppercase">
                        {fileName}
                    </span>
                    <span className="shrink-0 rounded-full bg-foreground/[0.06] px-1.5 py-px font-mono text-[10px] text-muted-foreground tabular-nums">
                        {rows.filter((r) => r.key.trim()).length}
                    </span>
                    {isModified && (
                        <span className="shrink-0 rounded-full bg-foreground/[0.07] px-2 py-0.5 text-[10px] font-medium text-foreground/70">
                            Unsaved
                        </span>
                    )}
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                    <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={() => setImportOpen(true)}
                        className="h-7 gap-1.5 rounded-lg px-2 text-xs font-medium text-muted-foreground hover:text-foreground"
                    >
                        <FileDown className="size-3.5" />
                        Import
                    </Button>
                    <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={handleExportFile}
                        className="h-7 gap-1.5 rounded-lg px-2 text-xs font-medium text-muted-foreground hover:text-foreground"
                    >
                        <Download className="size-3.5" />
                        Export
                    </Button>
                    <button
                        type="button"
                        onClick={() => void handleExportCopy()}
                        title="Copy as .env text"
                        aria-label="Copy variables as .env text"
                        className="flex size-7 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                    >
                        <Copy className="size-3.5" />
                    </button>
                    <button
                        type="button"
                        onClick={toggleAll}
                        title={showValues ? 'Hide values' : 'Show values'}
                        aria-label={showValues ? 'Hide values' : 'Show values'}
                        className="flex size-7 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
                    >
                        {showValues ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                    </button>
                </div>
            </div>

            <div className="min-h-0 flex-1 overflow-y-auto">
                {rows.length === 0 ? (
                    <div className="flex flex-col items-center justify-center gap-2.5 px-4 py-10 text-center">
                        <div className="flex size-9 items-center justify-center rounded-full bg-muted/60">
                            <KeyRound className="size-4 text-muted-foreground" />
                        </div>
                        <p className="text-xs text-muted-foreground">
                            No variables yet — add one below or import a .env file.
                        </p>
                    </div>
                ) : (
                    rows.map((r, i) => {
                        const visible = showValues || revealed.has(i);

                        return (
                            <div
                                key={i}
                                className="group grid h-11 grid-cols-[minmax(0,2fr)_1px_minmax(0,3fr)_auto] items-stretch border-b border-border/60 transition-colors focus-within:bg-accent/40 hover:bg-accent/30"
                            >
                                <input
                                    value={r.key}
                                    spellCheck={false}
                                    onChange={(e) =>
                                        setAt(i, {
                                            key: e.target.value.toUpperCase(),
                                        })
                                    }
                                    placeholder="KEY"
                                    className="h-full w-full min-w-0 border-0 bg-transparent px-3 font-mono text-xs font-semibold tracking-wide text-foreground uppercase placeholder:text-muted-foreground/50 focus:outline-none"
                                />
                                <div className="self-stretch bg-border/60" />
                                <input
                                    value={r.value}
                                    type={visible ? 'text' : 'password'}
                                    autoComplete="new-password"
                                    spellCheck={false}
                                    onChange={(e) => setAt(i, { value: e.target.value })}
                                    placeholder="value"
                                    className="h-full w-full min-w-0 border-0 bg-transparent px-3 font-mono text-xs text-foreground placeholder:text-muted-foreground/50 focus:outline-none"
                                />
                                <div className="flex items-center pr-1.5">
                                    {!showValues && (
                                        <button
                                            type="button"
                                            onClick={() => toggleAt(i)}
                                            aria-label={`${visible ? 'Hide' : 'Show'} value of ${r.key || 'variable'}`}
                                            className="flex size-7 cursor-pointer items-center justify-center rounded-md text-muted-foreground/60 transition-colors hover:bg-muted hover:text-foreground"
                                        >
                                            {visible ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                                        </button>
                                    )}
                                    <button
                                        type="button"
                                        onClick={() => removeAt(i)}
                                        aria-label={`Remove ${r.key || 'variable'}`}
                                        className="flex size-7 cursor-pointer items-center justify-center rounded-md text-muted-foreground/50 opacity-0 transition-all group-hover:text-muted-foreground group-hover:opacity-100 hover:bg-red-500/10 hover:text-red-600 dark:hover:text-red-400 focus-visible:opacity-100"
                                    >
                                        <Trash2 className="size-3.5" />
                                    </button>
                                </div>
                            </div>
                        );
                    })
                )}
            </div>

            <button
                type="button"
                onClick={addRow}
                className="flex shrink-0 cursor-pointer items-center gap-2 border-t border-border/50 bg-muted/20 px-3 py-2.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-muted/40 hover:text-foreground"
            >
                <span className="flex size-[18px] items-center justify-center rounded-[5px] border border-dashed border-border">
                    <Plus className="size-3" />
                    <span className="sr-only">Add</span>
                </span>
                Add variable
            </button>

            {importOpen && (
                <div
                    className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs"
                    onClick={() => setImportOpen(false)}
                >
                    <div
                        className="w-full max-w-md rounded-xl border border-border bg-card p-5 shadow-xl"
                        onClick={(e) => e.stopPropagation()}
                    >
                        <div className="flex items-start justify-between gap-2">
                            <div>
                                <h3 className="text-sm font-semibold text-foreground">Import from .env</h3>
                                <p className="mt-1 text-xs text-muted-foreground">
                                    Paste the whole file — comments and blank lines are ignored, and keys that already
                                    exist get updated.
                                </p>
                            </div>
                            <button
                                type="button"
                                onClick={() => setImportOpen(false)}
                                className="rounded-md p-1 text-muted-foreground hover:bg-muted hover:text-foreground"
                            >
                                <X className="size-4" />
                            </button>
                        </div>
                        <textarea
                            value={importText}
                            onChange={(e) => setImportText(e.target.value)}
                            placeholder={'DB_HOST=localhost\nDB_PORT=5432\n# a comment'}
                            spellCheck={false}
                            rows={7}
                            className="mt-4 w-full resize-y rounded-lg border border-border bg-card p-3 font-mono text-xs text-foreground placeholder:text-muted-foreground/50 focus:border-foreground/30 focus:outline-none"
                        />
                        <div className="mt-4 flex justify-end gap-2">
                            <Button
                                type="button"
                                variant="ghost"
                                onClick={() => setImportOpen(false)}
                                className="h-8 text-xs"
                            >
                                Cancel
                            </Button>
                            <Button
                                type="button"
                                onClick={handleImport}
                                disabled={!importText.trim()}
                                className="h-8 px-4 text-xs"
                            >
                                Import
                            </Button>
                        </div>
                    </div>
                </div>
            )}
        </div>
    );
}
