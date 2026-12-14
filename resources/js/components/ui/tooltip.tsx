import { Tooltip as TooltipPrimitive } from '@base-ui/react/tooltip';
import { useEffect, useLayoutEffect, useRef, useState, type ReactElement, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { cn } from '../../lib/utils';

const surface =
    'z-[100] max-w-xs rounded-lg border border-border/80 bg-popover px-2.5 py-1 text-xs leading-snug font-medium text-popover-foreground shadow-[0_0_0_0.5px_rgba(0,0,0,0.04),0_2px_4px_-1px_rgba(0,0,0,0.05),0_8px_20px_-6px_rgba(0,0,0,0.16)]';

function TooltipProvider({ delay = 350, ...props }: TooltipPrimitive.Provider.Props) {
    return <TooltipPrimitive.Provider delay={delay} {...props} />;
}

/** Themed hover tooltip. `children` must be a single element that accepts a ref. */
function Tooltip({
    content,
    children,
    side = 'top',
    align = 'center',
    className,
}: {
    content: ReactNode;
    children: ReactElement;
    side?: 'top' | 'bottom' | 'left' | 'right';
    align?: 'start' | 'center' | 'end';
    className?: string;
}) {
    if (content == null || content === '' || content === false) {
        return children;
    }
    return (
        <TooltipPrimitive.Root>
            <TooltipPrimitive.Trigger render={children} />
            <TooltipPrimitive.Portal>
                <TooltipPrimitive.Positioner side={side} align={align} sideOffset={6} className="isolate z-[100]">
                    <TooltipPrimitive.Popup
                        className={cn(
                            surface,
                            'transition-opacity duration-150 ease-out data-[starting-style]:opacity-0 data-[ending-style]:opacity-0',
                            className,
                        )}
                    >
                        {content}
                    </TooltipPrimitive.Popup>
                </TooltipPrimitive.Positioner>
            </TooltipPrimitive.Portal>
        </TooltipPrimitive.Root>
    );
}

const SHOW_DELAY = 350;
const GAP = 8;

type Active = { text: string; rect: DOMRect };

function findTitled(target: EventTarget | null): HTMLElement | null {
    if (!(target instanceof Element)) {
        return null;
    }
    const el = target.closest<HTMLElement>('[title]');
    if (!el || el.tagName === 'IFRAME' || !el.getAttribute('title')?.trim()) {
        return null;
    }
    return el;
}

function TooltipBubble({ active }: { active: Active }) {
    const ref = useRef<HTMLDivElement>(null);
    const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
    const [shown, setShown] = useState(false);

    useEffect(() => {
        if (!pos) {
            return;
        }
        const frame = requestAnimationFrame(() => setShown(true));
        return () => cancelAnimationFrame(frame);
    }, [pos]);

    useLayoutEffect(() => {
        const node = ref.current;
        if (!node) {
            return;
        }
        const { width, height } = node.getBoundingClientRect();
        const { rect } = active;
        let top = rect.top - height - GAP;
        if (top < GAP) {
            top = rect.bottom + GAP;
        }
        const left = Math.min(Math.max(GAP, rect.left + rect.width / 2 - width / 2), window.innerWidth - width - GAP);
        setPos({ left, top });
    }, [active]);

    return (
        <div
            ref={ref}
            role="tooltip"
            style={{ left: pos?.left ?? 0, top: pos?.top ?? 0, visibility: pos ? 'visible' : 'hidden' }}
            className={cn(
                surface,
                'pointer-events-none fixed w-max whitespace-pre-line transition-opacity duration-150 ease-out',
                shown ? 'opacity-100' : 'opacity-0',
            )}
        >
            {active.text}
        </div>
    );
}

/**
 * Swaps every native `title="…"` hover tooltip in the app for the themed bubble above.
 * The title is lifted off the element while hovered (so the browser's own box never shows) and put back on leave.
 */
function GlobalTitleTooltips() {
    const [active, setActive] = useState<Active | null>(null);

    useEffect(() => {
        let current: HTMLElement | null = null;
        let saved = '';
        let timer: number | undefined;

        const restore = () => {
            window.clearTimeout(timer);
            if (current && saved && !current.hasAttribute('title')) {
                current.setAttribute('title', saved);
            }
            current = null;
            saved = '';
            setActive(null);
        };

        const begin = (el: HTMLElement, delay: number) => {
            restore();
            current = el;
            saved = el.getAttribute('title') ?? '';
            el.removeAttribute('title');
            timer = window.setTimeout(() => {
                if (current === el && el.isConnected) {
                    setActive({ text: saved, rect: el.getBoundingClientRect() });
                }
            }, delay);
        };

        const onOver = (event: PointerEvent) => {
            if (event.pointerType === 'touch') {
                return;
            }
            const el = findTitled(event.target);
            if (el && el !== current) {
                begin(el, SHOW_DELAY);
            } else if (!el && current && !(event.target instanceof Node && current.contains(event.target))) {
                restore();
            }
        };
        const onFocus = (event: FocusEvent) => {
            const el = findTitled(event.target);
            if (el && el !== current) {
                begin(el, 0);
            }
        };
        const onLeave = (event: Event) => {
            if (current && (!(event.target instanceof Node) || current.contains(event.target))) {
                restore();
            }
        };
        const onOut = (event: PointerEvent) => {
            if (current && !(event.relatedTarget instanceof Node && current.contains(event.relatedTarget))) {
                restore();
            }
        };

        document.addEventListener('pointerover', onOver, true);
        document.addEventListener('pointerout', onOut, true);
        document.addEventListener('focusin', onFocus, true);
        document.addEventListener('focusout', onLeave, true);
        document.addEventListener('pointerdown', onLeave, true);
        document.addEventListener('keydown', restore, true);
        window.addEventListener('scroll', restore, true);
        return () => {
            restore();
            document.removeEventListener('pointerover', onOver, true);
            document.removeEventListener('pointerout', onOut, true);
            document.removeEventListener('focusin', onFocus, true);
            document.removeEventListener('focusout', onLeave, true);
            document.removeEventListener('pointerdown', onLeave, true);
            document.removeEventListener('keydown', restore, true);
            window.removeEventListener('scroll', restore, true);
        };
    }, []);

    return active ? <TooltipBubble active={active} /> : null;
}

/** Mounts `GlobalTitleTooltips` once, outside the Inertia tree so it also covers auth/error pages. */
function installTitleTooltips() {
    if (typeof document === 'undefined' || document.getElementById('title-tooltips-root')) {
        return;
    }
    const host = document.createElement('div');
    host.id = 'title-tooltips-root';
    document.body.appendChild(host);
    createRoot(host).render(<GlobalTitleTooltips />);
}

export { Tooltip, TooltipProvider, GlobalTitleTooltips, installTitleTooltips };
