import { Check, Moon, Palette, Sun } from 'lucide-react';
import { useSyncExternalStore } from 'react';
import { Popover, PopoverContent, PopoverTrigger } from './ui/popover';

type Mode = 'light' | 'dark';
type PaletteOption = { id: string; name: string; swatches: string[]; only?: Mode };

// Swatches are each palette's dark background, border and accent (css/palettes.css).
const PALETTES: PaletteOption[] = [
    { id: 'default', name: 'OpenOxide', swatches: ['#000000', '#ffffff17', '#ededed'] },
    { id: 'charcoal', name: 'Panel Charcoal', swatches: ['#181818', '#2e2e31', '#3d6cf0'] },
    { id: 'github', name: 'GitHub', swatches: ['#0d1117', '#3d444d', '#1f6feb'] },
    { id: 'github-dimmed', name: 'GitHub Dimmed', swatches: ['#212830', '#3d444d', '#316dca'], only: 'dark' },
    { id: 'geist', name: 'Geist', swatches: ['oklch(0 0 0)', 'oklch(0.39 0 0)', 'oklch(0.946 0 0)'] },
    {
        id: 'cloudflare',
        name: 'Cloudflare',
        swatches: ['oklch(10% 0 0)', 'oklch(32% 0 0)', 'oklch(0.5772 0.2324 260)'],
    },
    { id: 'catppuccin', name: 'Catppuccin', swatches: ['#1e1e2e', '#313244', '#cba6f7'] },
    { id: 'rose-pine', name: 'Rosé Pine', swatches: ['#191724', '#403d52', '#c4a7e7'] },
    { id: 'dracula', name: 'Dracula', swatches: ['#282a36', '#44475a', '#bd93f9'] },
    { id: 'supabase', name: 'Supabase', swatches: ['#121212', '#2e2e2e', '#3ecf8e'] },
    { id: 'linear', name: 'Linear', swatches: ['#08090a', '#23252a', '#5e6ad2'] },
    { id: 'laravel', name: 'Laravel', swatches: ['#09090b', '#27272a', '#f53003'] },
    { id: 'stripe', name: 'Stripe', swatches: ['#0a1624', '#223750', '#665efd'] },
    { id: 'raycast', name: 'Raycast', swatches: ['#07080a', '#25272b', '#ff6363'] },
    { id: 'railway', name: 'Railway', swatches: ['#13111c', '#2e2a3d', '#b57bee'] },
    { id: 'sentry', name: 'Sentry', swatches: ['#1f1633', '#3d2f5c', '#6a5fc1'] },
];

const PALETTE_KEY = 'theme-palette';
const MODE_KEY = 'theme-mode';

function read(key: string) {
    try {
        return window.localStorage.getItem(key);
    } catch {
        return null;
    }
}

function write(key: string, value: string) {
    try {
        window.localStorage.setItem(key, value);
    } catch {
        // Storage blocked: the choice just won't survive a reload.
    }
}

const server = typeof window === 'undefined';
let theme = {
    palette: PALETTES.find((p) => !server && p.id === read(PALETTE_KEY)) ?? PALETTES[0],
    mode: (!server && read(MODE_KEY) === 'light' ? 'light' : 'dark') as Mode,
};
const serverTheme = theme;
const listeners = new Set<() => void>();

// A single-mode palette overrides the preference without overwriting it.
const effectiveMode = ({ palette, mode }: typeof theme) => palette.only ?? mode;

function apply() {
    const root = document.documentElement;
    if (theme.palette.id === 'default') delete root.dataset.palette;
    else root.dataset.palette = theme.palette.id;
    root.classList.toggle('dark', effectiveMode(theme) === 'dark');
}

// Applied at import so a reload doesn't flash the default theme.
if (!server) apply();

function update(change: Partial<typeof theme>) {
    theme = { ...theme, ...change };
    apply();
    listeners.forEach((listener) => listener());
}

function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => {
        listeners.delete(listener);
    };
}

const useTheme = () =>
    useSyncExternalStore(
        subscribe,
        () => theme,
        () => serverTheme,
    );

export const useDarkMode = () => effectiveMode(useTheme()) === 'dark';

const triggerClass =
    'flex size-8 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-accent hover:text-foreground';

export function ModeToggle() {
    const current = useTheme();
    const mode = effectiveMode(current);
    const { only, name } = current.palette;
    const next: Mode = mode === 'dark' ? 'light' : 'dark';
    const label = only ? `${name} is ${only} only` : `Switch to ${next} mode`;

    return (
        <button
            type="button"
            aria-label={label}
            title={label}
            disabled={only !== undefined}
            onClick={() => {
                update({ mode: next });
                write(MODE_KEY, next);
            }}
            className={`${triggerClass} disabled:cursor-not-allowed disabled:opacity-40`}
        >
            {mode === 'dark' ? <Moon className="size-4" /> : <Sun className="size-4" />}
        </button>
    );
}

export function PaletteMenu() {
    const current = useTheme();

    return (
        <Popover>
            <PopoverTrigger aria-label="Theme" title="Theme" className={triggerClass}>
                <Palette className="size-4" />
            </PopoverTrigger>
            <PopoverContent
                align="end"
                sideOffset={8}
                className="flex max-h-[min(26rem,var(--available-height))] w-64 flex-col overflow-hidden"
            >
                <p className="px-2 py-1 text-xs font-medium text-muted-foreground">Theme</p>
                <div className="min-h-0 overflow-y-auto overscroll-contain">
                    {PALETTES.map((palette) => (
                        <button
                            key={palette.id}
                            type="button"
                            aria-pressed={palette === current.palette}
                            onClick={() => {
                                update({ palette });
                                write(PALETTE_KEY, palette.id);
                            }}
                            className="flex h-9 w-full cursor-pointer items-center gap-2.5 rounded-md px-2 text-[13px] hover:bg-accent"
                        >
                            <span className="flex shrink-0 -space-x-1">
                                {palette.swatches.map((color, index) => (
                                    <span
                                        key={index}
                                        className="size-4 rounded-full border border-white/25"
                                        style={{ backgroundColor: color }}
                                    />
                                ))}
                            </span>
                            <span className="flex-1 truncate text-left">{palette.name}</span>
                            {palette.only && (
                                <span className="shrink-0 text-[11px] text-muted-foreground">
                                    {palette.only === 'dark' ? 'Dark only' : 'Light only'}
                                </span>
                            )}
                            {palette === current.palette && <Check className="size-3.5 text-primary" />}
                        </button>
                    ))}
                </div>
            </PopoverContent>
        </Popover>
    );
}
