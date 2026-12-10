import { type KeyboardEvent, type PointerEvent, useEffect, useState } from 'react';
import { Check, Pipette } from 'lucide-react';
import { cn } from '../../lib/utils';
import { Input } from '../ui/input';

/** Preset swatch palette shared by every tag color picker. */
const PRESET_COLORS = [
    '#3b82f6', // Blue
    '#10b981', // Green
    '#f59e0b', // Amber
    '#ef4444', // Red
    '#8b5cf6', // Purple
    '#ec4899', // Pink
    '#06b6d4', // Cyan
    '#64748b', // Slate
];

const HEX = /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i;

const normalize = (value: string) => {
    const v = value.trim().replace(/^#?/, '#');
    return HEX.test(v) ? v : null;
};

export function TagColorPicker({ color, onChange }: { color: string; onChange: (color: string) => void }) {
    const isPreset = PRESET_COLORS.some((c) => c.toLowerCase() === color.toLowerCase());
    const [open, setOpen] = useState(!isPreset);
    const [draft, setDraft] = useState(color);

    useEffect(() => setDraft(color), [color]);

    const commitDraft = (value: string) => {
        const hex = normalize(value);
        if (hex) onChange(hex.toLowerCase());
    };

    return (
        <div>
            <div className="flex flex-wrap items-center gap-2">
                {PRESET_COLORS.map((c) => {
                    const selected = color.toLowerCase() === c.toLowerCase();
                    return (
                        <button
                            key={c}
                            type="button"
                            onClick={() => {
                                setOpen(false);
                                onChange(c);
                            }}
                            aria-label={`Use ${c}`}
                            aria-pressed={selected}
                            className={cn(
                                'flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-full shadow-[inset_0_0_0_1px_rgba(0,0,0,0.08)] transition-transform dark:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.12)]',
                                selected
                                    ? 'scale-105 ring-2 ring-foreground/70 ring-offset-2 ring-offset-popover'
                                    : 'hover:scale-105',
                            )}
                            style={{ backgroundColor: c }}
                        >
                            {selected && (
                                <Check className="size-3.5 text-white drop-shadow-[0_1px_1px_rgba(0,0,0,0.3)]" />
                            )}
                        </button>
                    );
                })}

                <button
                    type="button"
                    onClick={() => setOpen((v) => !v)}
                    aria-expanded={open}
                    aria-label="Custom color"
                    title="Custom color"
                    className={cn(
                        'flex size-8 shrink-0 cursor-pointer items-center justify-center rounded-full shadow-[inset_0_0_0_1px_rgba(0,0,0,0.08)] transition-transform hover:scale-105 dark:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.12)]',
                        !isPreset && 'ring-2 ring-foreground/70 ring-offset-2 ring-offset-popover',
                    )}
                    style={{ backgroundColor: isPreset ? 'var(--muted)' : color }}
                >
                    <Pipette
                        className={cn(
                            'size-3.5',
                            isPreset ? 'text-muted-foreground' : 'text-white drop-shadow-[0_1px_1px_rgba(0,0,0,0.3)]',
                        )}
                    />
                </button>
            </div>

            {open && (
                <div className="mt-3 rounded-xl border border-border bg-secondary/40 p-3">
                    <ColorControls color={normalize(color) ?? '#3b82f6'} onChange={onChange} />
                    <div className="mt-3 flex items-center gap-2">
                        <span
                            className="size-6 shrink-0 rounded-full shadow-[inset_0_0_0_1px_rgba(0,0,0,0.1)] dark:shadow-[inset_0_0_0_1px_rgba(255,255,255,0.14)]"
                            style={{ backgroundColor: color }}
                        />
                        <Input
                            value={draft}
                            onChange={(e) => {
                                setDraft(e.target.value);
                                commitDraft(e.target.value);
                            }}
                            onBlur={() => setDraft(color)}
                            spellCheck={false}
                            maxLength={7}
                            aria-label="Hex color"
                            className="h-8 bg-background font-mono text-[13px] uppercase"
                        />
                    </div>
                </div>
            )}
        </div>
    );
}

type Hsv = { hue: number; saturation: number; value: number };

function fromHex(hex: string): Hsv {
    const digits = hex.slice(1);
    const full = digits.length === 3 ? digits.replace(/./g, (digit) => digit + digit) : digits;
    const [red, green, blue] = [0, 2, 4].map((offset) => parseInt(full.slice(offset, offset + 2), 16) / 255);
    const value = Math.max(red, green, blue);
    const chroma = value - Math.min(red, green, blue);
    let hue = 0;

    if (chroma) {
        if (value === red) hue = (green - blue) / chroma;
        else if (value === green) hue = 2 + (blue - red) / chroma;
        else hue = 4 + (red - green) / chroma;
    }

    return { hue: (hue * 60 + 360) % 360, saturation: value ? chroma / value : 0, value };
}

function toHex({ hue, saturation, value }: Hsv) {
    const channel = (offset: number) => {
        const position = (offset + hue / 60) % 6;
        const level = value - value * saturation * Math.max(0, Math.min(position, 4 - position, 1));
        return Math.round(level * 255)
            .toString(16)
            .padStart(2, '0');
    };

    return `#${channel(5)}${channel(3)}${channel(1)}`;
}

const clamp = (value: number) => Math.max(0, Math.min(1, value));
const POINTER_CLASSES =
    'pointer-events-none absolute top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 border-2 border-white shadow-[0_1px_3px_rgb(0_0_0/0.35)] group-focus-visible:ring-2 group-focus-visible:ring-ring dark:shadow-[0_0_0_1px_var(--border),0_1px_3px_rgb(0_0_0/0.6)]';

function ColorControls({ color, onChange }: { color: string; onChange: (color: string) => void }) {
    const [selection, setSelection] = useState(() => ({ hex: color, hsv: fromHex(color) }));
    const { hue, saturation, value } = selection.hex === color ? selection.hsv : fromHex(color);

    function update(hsv: Hsv) {
        const hex = toHex(hsv);
        setSelection({ hex, hsv });
        onChange(hex);
    }

    function pointer(event: PointerEvent<HTMLDivElement>, control: 'saturation' | 'hue') {
        if (event.type === 'pointerdown') {
            if (event.button !== 0) return;
            event.currentTarget.setPointerCapture(event.pointerId);
        } else if (!event.currentTarget.hasPointerCapture(event.pointerId)) {
            return;
        }
        const bounds = event.currentTarget.getBoundingClientRect();
        const x = clamp((event.clientX - bounds.left) / bounds.width);
        const y = clamp((event.clientY - bounds.top) / event.currentTarget.clientHeight);
        update(control === 'hue' ? { hue: x * 360, saturation, value } : { hue, saturation: x, value: 1 - y });
    }

    function keyboard(event: KeyboardEvent<HTMLDivElement>, control: 'saturation' | 'hue') {
        const horizontal = Number(event.key === 'ArrowRight') - Number(event.key === 'ArrowLeft');
        const vertical = Number(event.key === 'ArrowUp') - Number(event.key === 'ArrowDown');
        if (!horizontal && !vertical) return;
        event.preventDefault();
        update(
            control === 'hue'
                ? { hue: clamp(hue / 360 + (horizontal || vertical) * 0.01) * 360, saturation, value }
                : { hue, saturation: clamp(saturation + horizontal * 0.01), value: clamp(value + vertical * 0.01) },
        );
    }

    return (
        <div className="flex h-[168px] flex-col rounded-[var(--radius)] shadow-[0_0_0_1px_var(--border)]">
            <div
                role="slider"
                tabIndex={0}
                aria-label="Color saturation and brightness"
                aria-valuetext={`${Math.round(saturation * 100)}% saturation, ${Math.round(value * 100)}% brightness`}
                aria-valuenow={Math.round(saturation * 100)}
                onPointerDown={(event) => pointer(event, 'saturation')}
                onPointerMove={(event) => pointer(event, 'saturation')}
                onKeyDown={(event) => keyboard(event, 'saturation')}
                className="group relative flex-1 cursor-pointer touch-none rounded-t-[var(--radius)] border-b-[10px] border-black outline-none"
                style={{
                    backgroundClip: 'padding-box',
                    backgroundColor: `hsl(${hue} 100% 50%)`,
                    backgroundImage:
                        'linear-gradient(0deg, #000, transparent), linear-gradient(90deg, #fff, transparent)',
                }}
            >
                <span
                    className={cn(POINTER_CLASSES, 'size-[18px] rounded-full')}
                    style={{ left: `${saturation * 100}%`, top: `${(1 - value) * 100}%`, backgroundColor: color }}
                />
            </div>
            <div
                role="slider"
                tabIndex={0}
                aria-label="Hue"
                aria-valuemax={360}
                aria-valuenow={Math.round(hue)}
                onPointerDown={(event) => pointer(event, 'hue')}
                onPointerMove={(event) => pointer(event, 'hue')}
                onKeyDown={(event) => keyboard(event, 'hue')}
                className="group relative h-3 cursor-pointer touch-none rounded-b-[var(--radius)] outline-none"
                style={{ backgroundImage: 'linear-gradient(90deg, red, yellow, lime, cyan, blue, magenta, red)' }}
            >
                <span
                    className={cn(POINTER_CLASSES, 'size-3.5 rounded-sm')}
                    style={{ left: `${hue / 3.6}%`, backgroundColor: `hsl(${hue} 100% 50%)` }}
                />
            </div>
        </div>
    );
}
