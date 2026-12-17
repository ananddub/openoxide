import { useState } from 'react';
import { Input } from '../../ui/input';
import { AddRow, RemoveButton } from './fields';

interface Row {
    key: string;
    value: string;
}

interface KeyValueEditorProps {
    value: Record<string, string> | undefined;
    onChange: (value: Record<string, string> | undefined) => void;
    keyPlaceholder?: string;
    valuePlaceholder?: string;
    addLabel?: string;
}

/** Rows are local state so half-typed or duplicate keys survive until they're valid. */
export function KeyValueEditor({
    value,
    onChange,
    keyPlaceholder = 'key',
    valuePlaceholder = 'value',
    addLabel = 'Add',
}: KeyValueEditorProps) {
    const [rows, setRows] = useState<Row[]>(() =>
        Object.entries(value ?? {}).map(([key, val]) => ({ key, value: val })),
    );

    const update = (next: Row[]) => {
        setRows(next);
        const entries = next.filter((row) => row.key.trim()).map((row) => [row.key.trim(), row.value] as const);
        onChange(entries.length ? Object.fromEntries(entries) : undefined);
    };

    return (
        <div className="flex flex-col gap-2">
            {rows.map((row, index) => (
                <div key={index} className="flex items-center gap-1.5">
                    <Input
                        aria-label={`${keyPlaceholder} ${index + 1}`}
                        value={row.key}
                        placeholder={keyPlaceholder}
                        className="font-mono"
                        onChange={(event) =>
                            update(rows.map((r, i) => (i === index ? { ...r, key: event.target.value } : r)))
                        }
                    />
                    <Input
                        aria-label={`${valuePlaceholder} ${index + 1}`}
                        value={row.value}
                        placeholder={valuePlaceholder}
                        className="font-mono"
                        onChange={(event) =>
                            update(rows.map((r, i) => (i === index ? { ...r, value: event.target.value } : r)))
                        }
                    />
                    <RemoveButton label="Remove row" onClick={() => update(rows.filter((_, i) => i !== index))} />
                </div>
            ))}
            <AddRow label={addLabel} onAdd={() => setRows([...rows, { key: '', value: '' }])} />
        </div>
    );
}
