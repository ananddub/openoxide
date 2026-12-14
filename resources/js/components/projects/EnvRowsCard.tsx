import { Check, Copy, Download, Eye, EyeOff, FileDown, Plus, Search, Trash2, X } from 'lucide-react';
import { type ReactNode, useEffect, useRef, useState } from 'react';
import { toast } from '../../lib/toast';
import { cn } from '../../lib/utils';
import { Button } from '../ui/button';
import { copyText } from '../../lib/clipboard';
import { LOG_SURFACE } from '../services/LogViewer';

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

// The column labels and every row share these tracks, so the rule between Key and Value runs unbroken.
const COLUMNS = 'grid grid-cols-[minmax(0,1fr)_5rem] @sm:grid-cols-[36%_minmax(0,1fr)_5rem]';
const FIELD =
    'h-9 w-full min-w-0 border-0 bg-transparent font-mono text-xs text-foreground outline-none placeholder:text-muted-foreground/50 focus-visible:ring-1 focus-visible:ring-ring focus-visible:ring-inset @sm:h-11';

function ToolButton({
    label,
    children,
    ...props
}: { label: string; children: ReactNode } & React.ComponentProps<typeof Button>) {
    return (
        <Button type="button" variant="ghost" size="icon-sm" aria-label={label} title={label} {...props}>
            {children}
        </Button>
    );
}

export function EnvRowsCard({
    rows,
    onRowsChange,
    fileName,
    flush = false,
    isModified = false,
}: {
    rows: EnvRow[];
    onRowsChange: (updater: (prev: EnvRow[]) => EnvRow[]) => void;
    fileName: string;
    /** Span a side panel edge to edge, fill its height, and drop the side borders it already has. */
    flush?: boolean;
    /** Marks unsaved edits where the surrounding panel does not. */
    isModified?: boolean;
}) {
    const [showValues, setShowValues] = useState(false);
    const [revealed, setRevealed] = useState<ReadonlySet<number>>(new Set());
    const [query, setQuery] = useState('');
    const [editing, setEditing] = useState<number | null>(null);
    const [importOpen, setImportOpen] = useState(false);
    const [importText, setImportText] = useState('');
    const [copied, setCopied] = useState(false);
    const searchRef = useRef<HTMLInputElement>(null);
    const importButtonRef = useRef<HTMLButtonElement>(null);
    const focusLastKey = useRef(false);

    const named = rows.filter((r) => r.key.trim()).length;
    const needle = query.trim().toLowerCase();
    // The row being edited stays put even while its key stops matching.
    const visibleRows = rows
        .map((row, index) => ({ row, index }))
        .filter(({ row, index }) => !needle || index === editing || row.key.toLowerCase().includes(needle));

    useEffect(() => {
        const onKey = (e: KeyboardEvent) => {
            if (e.defaultPrevented || !(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== 'f') return;
            const search = searchRef.current;
            if (!search?.getClientRects().length) return;
            const dialog = document.activeElement?.closest('[role="dialog"]');
            if (dialog && !dialog.contains(search)) return;
            e.preventDefault();
            search.focus();
            search.select();
        };
        window.addEventListener('keydown', onKey);
        return () => window.removeEventListener('keydown', onKey);
    }, []);

    const setAt = (i: number, patch: Partial<EnvRow>) =>
        onRowsChange((prev) => prev.map((r, idx) => (idx === i ? { ...r, ...patch } : r)));

    const removeAt = (i: number) => {
        onRowsChange((prev) => prev.filter((_, idx) => idx !== i));
        setEditing(null);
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

    const addRow = () => {
        setQuery('');
        focusLastKey.current = true;
        onRowsChange((prev) => [...prev, { key: '', value: '' }]);
    };

    const closeImport = () => {
        // Focus moves before the textarea unmounts, or the panel claims it.
        importButtonRef.current?.focus();
        setImportOpen(false);
        setImportText('');
    };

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
        setQuery('');
        closeImport();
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
        if (!(await copyText(serializeEnv(rows)))) return;
        setCopied(true);
        toast.success('Copied to clipboard');
        setTimeout(() => setCopied(false), 1500);
    };

    const inset = flush ? 'px-6' : 'px-3';
    const cellStart = flush ? 'pl-6' : 'pl-3';
    // The button pads its own label, so it starts that much further out to line up with the keys.
    const addInset = flush ? 'px-4' : 'px-1';

    return (
        <div
            className={cn(
                '@container flex min-h-0 flex-col overflow-hidden border-border',
                flush ? 'flex-1 border-y' : 'rounded-lg border',
            )}
        >
            <div
                className={cn(
                    'flex shrink-0 flex-wrap items-center gap-x-3 gap-y-2 border-b border-border',
                    'py-2.5',
                    inset,
                )}
            >
                <span className="text-xs text-muted-foreground tabular-nums">
                    {needle ? `${visibleRows.length} of ` : ''}
                    {named} {named === 1 ? 'variable' : 'variables'}
                    {isModified && ' · Unsaved'}
                </span>

                <div className="relative ml-auto min-w-36 flex-1 @sm:max-w-64">
                    <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <input
                        ref={searchRef}
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        onKeyDown={(e) => {
                            // Inside a form, Enter here would save.
                            if (e.key === 'Enter') e.preventDefault();
                            if (e.key !== 'Escape' || !query) return;
                            e.stopPropagation();
                            setQuery('');
                        }}
                        aria-label="Find variable by key"
                        placeholder="Find by key"
                        className="h-8 w-full rounded-md border border-border bg-transparent pr-14 pl-8 text-[13px] text-foreground outline-none placeholder:text-muted-foreground focus:border-ring"
                    />
                    <kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 font-mono text-[11px] text-muted-foreground/60 select-none">
                        Ctrl+F
                    </kbd>
                </div>

                <div
                    role="toolbar"
                    aria-label="Variable actions"
                    className="flex items-center gap-1 text-muted-foreground"
                >
                    <ToolButton
                        label={showValues ? 'Hide values' : 'Show values'}
                        onClick={toggleAll}
                        className={cn(showValues && 'bg-muted text-foreground')}
                    >
                        {showValues ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                    </ToolButton>
                    <Button
                        ref={importButtonRef}
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={() => setImportOpen(true)}
                        className="h-7 gap-1.5 rounded-lg px-2 text-xs font-medium text-muted-foreground hover:text-foreground"
                    >
                        <FileDown className="size-3.5" />
                        Import
                    </Button>
                    <ToolButton label={`Download ${fileName}`} disabled={!named} onClick={handleExportFile}>
                        <Download className="size-3.5" />
                    </ToolButton>
                    <ToolButton
                        label="Copy variables as .env text"
                        disabled={!named}
                        onClick={() => void handleExportCopy()}
                    >
                        {copied ? <Check className="size-3.5 text-success" /> : <Copy className="size-3.5" />}
                    </ToolButton>
                </div>
            </div>

            {importOpen && (
                <div
                    className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4 backdrop-blur-xs"
                    onClick={closeImport}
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
                                onClick={closeImport}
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
                            <Button type="button" variant="ghost" onClick={closeImport} className="h-8 text-xs">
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
            <div className={cn('min-h-0 flex-1 overflow-y-auto', LOG_SURFACE)}>
                {visibleRows.length > 0 && (
                    <div
                        aria-hidden
                        className={cn(
                            COLUMNS,
                            'sticky top-0 z-10 hidden border-b border-border text-[11px] font-medium text-muted-foreground @sm:grid',
                            LOG_SURFACE,
                        )}
                    >
                        <span className={cn('py-2', cellStart)}>Key</span>
                        <span className="border-l border-border py-2 pl-3">Value</span>
                    </div>
                )}

                <ul>
                    {visibleRows.map(({ row, index }) => {
                        const visible = showValues || revealed.has(index);
                        const name = row.key || `row ${index + 1}`;

                        return (
                            <li
                                key={index}
                                onFocus={() => setEditing(index)}
                                onBlur={(e) => {
                                    if (!e.currentTarget.contains(e.relatedTarget)) setEditing(null);
                                }}
                                className={cn(COLUMNS, 'group border-b border-border')}
                            >
                                <input
                                    ref={(input) => {
                                        if (!input || !focusLastKey.current || index !== rows.length - 1) return;
                                        focusLastKey.current = false;
                                        input.focus();
                                    }}
                                    value={row.key}
                                    spellCheck={false}
                                    onChange={(e) => setAt(index, { key: e.target.value.toUpperCase() })}
                                    placeholder="KEY"
                                    aria-label={`Key, row ${index + 1}`}
                                    className={cn(FIELD, cellStart, 'pr-2 font-semibold text-ellipsis uppercase')}
                                />
                                <input
                                    value={row.value}
                                    type={visible ? 'text' : 'password'}
                                    autoComplete="new-password"
                                    spellCheck={false}
                                    onChange={(e) => setAt(index, { value: e.target.value })}
                                    placeholder="value"
                                    aria-label={`Value of ${name}`}
                                    className={cn(
                                        FIELD,
                                        cellStart,
                                        'col-span-2 row-start-2 pr-2 @sm:col-span-1 @sm:col-start-2 @sm:row-start-1 @sm:border-l @sm:border-border @sm:pl-3',
                                    )}
                                />
                                <div className="col-start-2 row-start-1 flex items-center justify-end gap-1 pr-2 text-muted-foreground @sm:col-start-3">
                                    <ToolButton
                                        label={`${visible ? 'Hide' : 'Show'} value of ${name}`}
                                        disabled={showValues}
                                        onClick={() => toggleAt(index)}
                                        className="[@media(hover:hover)]:opacity-0 [@media(hover:hover)]:group-hover:opacity-100 focus-visible:opacity-100"
                                    >
                                        {visible ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                                    </ToolButton>
                                    <ToolButton
                                        label={`Remove ${name}`}
                                        onClick={() => removeAt(index)}
                                        className="hover:bg-danger-bg hover:text-danger"
                                    >
                                        <Trash2 className="size-3.5" />
                                    </ToolButton>
                                </div>
                            </li>
                        );
                    })}
                </ul>

                {visibleRows.length === 0 && (
                    <p className={cn('pt-3 pb-1 text-xs leading-5 text-muted-foreground', inset)}>
                        {needle
                            ? `No key matches "${query.trim()}".`
                            : 'No variables yet. Add one below or import a .env file.'}
                    </p>
                )}

                <div className={cn('py-2', addInset)}>
                    <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        onClick={addRow}
                        className="px-2 text-muted-foreground hover:text-foreground"
                    >
                        <Plus className="size-3.5" />
                        Add variable
                    </Button>
                </div>
            </div>
        </div>
    );
}
