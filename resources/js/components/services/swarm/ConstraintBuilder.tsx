import { Input } from '../../ui/input';
import { SearchSelect } from '../../ui/search-select';
import { AddRow, EmptyNote, OptionSelect, RemoveButton, RowError } from './fields';

const PRESETS = ['node.role==worker', 'node.role==manager', 'node.platform.arch==amd64'];

interface ConstraintRow {
    key: string;
    operator: '==' | '!=';
    value: string;
}

export function parseConstraint(constraint: string): ConstraintRow {
    const match = constraint.match(/^\s*(.*?)\s*(==|!=)\s*(.*?)\s*$/);
    if (!match) return { key: constraint.trim(), operator: '==', value: '' };
    return { key: match[1], operator: match[2] as '==' | '!=', value: match[3] };
}

export function formatConstraint({ key, operator, value }: ConstraintRow): string {
    return `${key.trim()}${operator}${value.trim()}`;
}

const LABEL_PREFIXES = ['node.labels.', 'engine.labels.'];

const KNOWN_KEYS = [
    { value: 'node.role', label: 'node.role', values: ['manager', 'worker'] },
    {
        value: 'node.platform.os',
        label: 'node.platform.os',
        values: ['linux', 'windows'],
    },
    {
        value: 'node.platform.arch',
        label: 'node.platform.arch',
        values: ['amd64', 'arm64'],
    },
    { value: 'node.hostname', label: 'node.hostname', values: undefined },
    { value: 'node.id', label: 'node.id', values: undefined },
    { value: 'node.labels.', label: 'node.labels.*', values: undefined },
    { value: 'engine.labels.', label: 'engine.labels.*', values: undefined },
];

/** Splits `node.labels.zone` into the picker key `node.labels.` and its dynamic suffix `zone`. */
function splitKey(key: string) {
    const prefix = LABEL_PREFIXES.find((p) => key.startsWith(p));
    return prefix ? { kind: prefix, suffix: key.slice(prefix.length) } : { kind: key, suffix: '' };
}

interface ConstraintBuilderProps {
    value: string[];
    onChange: (value: string[]) => void;
    /** Node label keys known from the cluster, offered as one-click `node.labels.<key>==` presets. */
    nodeLabels?: string[];
    /** Hostnames of nodes this service already runs on, offered as `node.hostname==` presets. */
    nodeHostnames?: string[];
}

/** Key / operator / value rows serialised as `node.role==worker`; known keys and values are picked, never typed. */
export function ConstraintBuilder({ value, onChange, nodeLabels = [], nodeHostnames = [] }: ConstraintBuilderProps) {
    const rows = value.map(parseConstraint);
    const presets = [
        ...PRESETS,
        ...nodeHostnames.map((host) => `node.hostname==${host}`),
        ...nodeLabels.map((label) => `node.labels.${label}==`),
    ].filter((preset) => !value.includes(preset));

    const replace = (index: number, row: ConstraintRow) =>
        onChange(value.map((existing, i) => (i === index ? formatConstraint(row) : existing)));

    return (
        <div className="flex flex-col gap-2">
            {rows.length === 0 && <EmptyNote>No constraints. Tasks can run on any node.</EmptyNote>}
            {rows.map((row, index) => {
                const { kind, suffix } = splitKey(row.key);
                const known = KNOWN_KEYS.find((option) => option.value === kind);
                const options = known
                    ? KNOWN_KEYS
                    : [...KNOWN_KEYS, { value: kind, label: kind || 'Custom key', values: undefined }];
                const isLabel = LABEL_PREFIXES.includes(kind);
                const values = known?.values;
                const valueOptions =
                    values && row.value && !values.includes(row.value) ? [...values, row.value] : values;
                return (
                    <div key={index} className="flex flex-col gap-1">
                        <div className="flex flex-wrap items-center gap-1.5 sm:flex-nowrap">
                            <SearchSelect
                                aria-label={`Constraint key ${index + 1}`}
                                className="min-w-0 flex-1 font-mono"
                                searchable={false}
                                value={kind}
                                options={options.map((option) => ({
                                    value: option.value,
                                    label: option.label,
                                }))}
                                onValueChange={(next) =>
                                    replace(index, {
                                        key: next,
                                        operator: row.operator,
                                        value: '',
                                    })
                                }
                            />
                            {isLabel && (
                                <Input
                                    aria-label={`Label name ${index + 1}`}
                                    value={suffix}
                                    placeholder="label name"
                                    className="min-w-0 flex-1 font-mono"
                                    onChange={(event) =>
                                        replace(index, {
                                            ...row,
                                            key: `${kind}${event.target.value}`,
                                        })
                                    }
                                />
                            )}
                            <OptionSelect
                                label={`Constraint operator ${index + 1}`}
                                value={row.operator}
                                options={['==', '!=']}
                                className="w-20 shrink-0 font-mono"
                                onChange={(operator) => replace(index, { ...row, operator: operator as '==' | '!=' })}
                            />
                            {valueOptions ? (
                                <OptionSelect
                                    label={`Constraint value ${index + 1}`}
                                    value={row.value || valueOptions[0]}
                                    options={valueOptions}
                                    className="min-w-0 flex-1 font-mono"
                                    onChange={(next) => replace(index, { ...row, value: next })}
                                />
                            ) : (
                                <Input
                                    aria-label={`Constraint value ${index + 1}`}
                                    value={row.value}
                                    placeholder="value"
                                    className="min-w-0 flex-1 font-mono"
                                    onChange={(event) => replace(index, { ...row, value: event.target.value })}
                                />
                            )}
                            <RemoveButton
                                label="Remove constraint"
                                onClick={() => onChange(value.filter((_, i) => i !== index))}
                            />
                        </div>
                        <RowError path={`placement.Constraints[${index}]`} />
                    </div>
                );
            })}
            <AddRow
                label="Add constraint"
                presets={presets}
                showPresets={rows.length < 3}
                onAdd={() => onChange([...value, 'node.role==worker'])}
                onPreset={(preset) => onChange([...value, preset])}
            />
        </div>
    );
}
