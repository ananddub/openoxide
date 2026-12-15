import { Check, ClipboardPaste, Copy, Eye, EyeOff, KeyRound, Plus, Search, Trash2 } from 'lucide-react';
import { type ClipboardEvent, type ReactNode, useEffect, useRef, useState } from 'react';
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
        const quote = value[0] === '"' || value[0] === "'" ? value[0] : null;
        const close = quote ? value.indexOf(quote, 1) : -1;
        if (quote && close > 0) {
            value = value.slice(1, close);
        } else {
            // A trailing ` # note` is a comment, but a bare `#` inside a value is not.
            value = value.replace(/\s+#.*$/, '');
        }
        rows.push({ key, value });
    }
    return rows;
}

/** A pointer into the Vault, not a secret itself, so it is shown as written. */
export const isVaultReference = (value: string): boolean =>
    value.startsWith('vault://') || /\$\{\{\s*vault\./.test(value);

export const serializeEnv = (rows: EnvRow[]): string =>
    rows
        .filter((r) => r.key.trim())
        .map((r) => `${r.key.trim()}=${r.value}`)
        .join('\n');

// The column labels and every row share these tracks, so the rule between Key and Value runs unbroken.
const COLUMNS = 'grid grid-cols-[minmax(0,1fr)_5rem] @sm:grid-cols-[36%_minmax(0,1fr)_5rem]';
const FIELD =
    'h-9 w-full min-w-0 border-0 bg-transparent font-mono text-xs text-foreground outline-none placeholder:text-muted-foreground focus-visible:ring-1 focus-visible:ring-ring focus-visible:ring-inset @sm:h-11';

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
    const [copied, setCopied] = useState(false);
    const searchRef = useRef<HTMLInputElement>(null);
    const focusLastKey = useRef(false);

    const named = rows.filter((r) => r.key.trim()).length;
    const needle = query.trim().toLowerCase();
    const keys = rows.map((r) => r.key.trim()).filter(Boolean);
    const duplicates = new Set(keys.filter((key, i) => keys.indexOf(key) !== i));
    const unnamed = rows.filter((r) => !r.key.trim() && r.value).length;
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

    const applyPastedRows = (incoming: EnvRow[], targetIndex?: number) => {
        const unique = new Set(incoming.map((r) => r.key));
        const updated = rows.filter((r) => unique.has(r.key)).length;
        onRowsChange((prev) => {
            const next = prev.filter((row, idx) => {
                if (idx !== targetIndex && prev.length !== 1) return true;
                return Boolean(row.key.trim() || row.value);
            });
            for (const { key, value } of incoming) {
                const at = next.findIndex((r) => r.key === key);
                if (at === -1) next.push({ key, value });
                else next[at] = { key, value };
            }
            return next;
        });
        setRevealed(new Set());
        setQuery('');
        toast.success(
            `Pasted ${unique.size} variable${unique.size === 1 ? '' : 's'}${updated ? ` · ${updated} overwritten` : ''}`,
        );
    };

    const handlePaste = (e: ClipboardEvent, target: 'key' | 'value' | 'container', rowIndex?: number) => {
        if (
            target === 'container' &&
            (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)
        ) {
            return;
        }
        const text = e.clipboardData?.getData('text/plain') ?? '';
        if (!text) return;

        const hasNewline = /\r?\n/.test(text);
        if (target === 'value' && !hasNewline) return;
        if (target === 'key' && !hasNewline && !text.includes('=')) return;

        const incoming = parseEnv(text);
        if (incoming.length === 0) return;

        e.preventDefault();
        e.stopPropagation();
        applyPastedRows(incoming, rowIndex);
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
            tabIndex={-1}
            onPaste={(e) => handlePaste(e, 'container')}
            className={cn(
                '@container flex min-h-0 flex-col overflow-hidden border-border outline-none',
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
                {(duplicates.size > 0 || unnamed > 0) && (
                    <span className="text-xs text-warning" role="status">
                        {duplicates.size > 0 &&
                            `${duplicates.size} duplicate ${duplicates.size === 1 ? 'key' : 'keys'}`}
                        {duplicates.size > 0 && unnamed > 0 && ' · '}
                        {unnamed > 0 && `${unnamed} without a key (not saved)`}
                    </span>
                )}

                <div className="relative ml-auto min-w-36 flex-1 @sm:max-w-64">
                    <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                    <input
                        ref={searchRef}
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        // A sheet opens with focus here, so a whole file pasted now still lands.
                        onPaste={(e) => handlePaste(e, 'value')}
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
                    <kbd className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 font-mono text-[11px] text-muted-foreground select-none">
                        Ctrl+F
                    </kbd>
                </div>

                <div
                    role="toolbar"
                    aria-label="Variable actions"
                    className="flex items-center gap-1 text-muted-foreground"
                >
                    <ToolButton
                        label={showValues ? 'Hide all values' : 'Reveal all values'}
                        onClick={toggleAll}
                        className={cn(showValues && 'bg-muted text-foreground')}
                    >
                        {showValues ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                    </ToolButton>
                    <ToolButton label="Copy .env" disabled={!named} onClick={() => void handleExportCopy()}>
                        {copied ? <Check className="size-3.5 text-success" /> : <Copy className="size-3.5" />}
                    </ToolButton>
                </div>
            </div>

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
                        const vault = isVaultReference(row.value);
                        const visible = showValues || revealed.has(index) || vault;
                        const name = row.key || `row ${index + 1}`;
                        const duplicate = duplicates.has(row.key.trim());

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
                                        input.scrollIntoView({ block: 'nearest' });
                                    }}
                                    value={row.key}
                                    spellCheck={false}
                                    onChange={(e) => setAt(index, { key: e.target.value.toUpperCase() })}
                                    onPaste={(e) => handlePaste(e, 'key', index)}
                                    onKeyDown={(e) => {
                                        if (e.key !== 'Enter') return;
                                        e.preventDefault();
                                        e.currentTarget.parentElement?.querySelectorAll('input')[1]?.focus();
                                    }}
                                    placeholder="KEY"
                                    aria-label={`Key, row ${index + 1}`}
                                    aria-invalid={duplicate || undefined}
                                    title={duplicate ? 'Duplicate key' : undefined}
                                    className={cn(
                                        FIELD,
                                        cellStart,
                                        'pr-2 font-semibold text-ellipsis uppercase',
                                        duplicate && 'bg-warning-bg text-warning',
                                    )}
                                />
                                <input
                                    value={row.value}
                                    type={visible ? 'text' : 'password'}
                                    autoComplete="new-password"
                                    spellCheck={false}
                                    onChange={(e) => setAt(index, { value: e.target.value })}
                                    onPaste={(e) => handlePaste(e, 'value', index)}
                                    onKeyDown={(e) => {
                                        if (e.key !== 'Enter') return;
                                        e.preventDefault();
                                        const next =
                                            e.currentTarget.parentElement?.nextElementSibling?.querySelector('input');
                                        if (next) next.focus();
                                        else if (row.key.trim()) addRow();
                                    }}
                                    placeholder="value"
                                    aria-label={`Value of ${name}`}
                                    className={cn(
                                        FIELD,
                                        cellStart,
                                        'col-span-2 row-start-2 pr-2 @sm:col-span-1 @sm:col-start-2 @sm:row-start-1 @sm:border-l @sm:border-border @sm:pl-3',
                                    )}
                                />
                                <div className="col-start-2 row-start-1 flex items-center justify-end gap-1 pr-2 text-muted-foreground @sm:col-start-3">
                                    {vault && (
                                        <span
                                            title="Resolved from the Vault on deploy"
                                            className="mr-1 inline-flex items-center gap-1 rounded-full border border-border px-1.5 py-0.5 text-[10px] font-medium text-muted-foreground"
                                        >
                                            <KeyRound className="size-2.5" />
                                            Vault
                                        </span>
                                    )}
                                    {!vault && (
                                        <ToolButton
                                            label={`${visible ? 'Hide' : 'Show'} value of ${name}`}
                                            disabled={showValues}
                                            onClick={() => toggleAt(index)}
                                            className="[@media(hover:hover)]:opacity-0 [@media(hover:hover)]:group-hover:opacity-100 focus-visible:opacity-100"
                                        >
                                            {visible ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                                        </ToolButton>
                                    )}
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

                {visibleRows.length === 0 && needle && (
                    <p className={cn('pt-3 pb-1 text-xs leading-5 text-muted-foreground', inset)}>
                        No key matches &ldquo;{query.trim()}&rdquo;.
                    </p>
                )}

                {rows.length === 0 && (
                    <div className="flex flex-col items-center gap-3 px-6 py-12 text-center">
                        <span className="flex size-10 items-center justify-center rounded-full border border-border text-muted-foreground">
                            <ClipboardPaste className="size-4" />
                        </span>
                        <div className="space-y-1">
                            <p className="text-sm font-medium text-foreground">No variables yet</p>
                            <p className="text-xs leading-5 text-muted-foreground">
                                Paste a <span className="font-mono">.env</span> file with{' '}
                                <kbd className="font-mono text-foreground">Ctrl+V</kbd>, or add one by hand.
                            </p>
                        </div>
                        <Button type="button" variant="outline" size="sm" onClick={addRow}>
                            <Plus className="size-3.5" />
                            Add variable
                        </Button>
                    </div>
                )}

                <div
                    className={cn('flex flex-wrap items-center gap-x-2 py-2', addInset, rows.length === 0 && 'hidden')}
                >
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
                    <span className="text-xs text-muted-foreground">or paste .env with Ctrl+V</span>
                </div>
            </div>
        </div>
    );
}
