import * as React from 'react';
import { Select as SelectPrimitive } from '@base-ui/react/select';
import { CheckIcon, ChevronDownIcon } from 'lucide-react';
import { cn } from '../../lib/utils';

function Select<Value, Multiple extends boolean | undefined = false>({
    children,
    items,
    ...props
}: SelectPrimitive.Root.Props<Value, Multiple>) {
    type Items = SelectPrimitive.Root.Props<Value, Multiple>['items'];
    const derivedItems = React.useMemo<Items>(() => {
        if (items !== undefined) return items;
        const collected: Array<{ value: unknown; label: React.ReactNode }> = [];
        const seen = new Set<unknown>();
        const walk = (nodes: React.ReactNode) => {
            React.Children.forEach(nodes, (child) => {
                if (!React.isValidElement(child)) return;
                const cp = child.props as {
                    value?: unknown;
                    children?: React.ReactNode;
                };
                if (child.type === SelectItem && cp.value !== undefined && !seen.has(cp.value)) {
                    seen.add(cp.value);
                    collected.push({ value: cp.value, label: cp.children });
                }
                if (cp.children) walk(cp.children);
            });
        };
        walk(children);
        return collected.length ? (collected as unknown as Items) : undefined;
    }, [children, items]);

    return (
        <SelectPrimitive.Root items={derivedItems} {...props}>
            {children}
        </SelectPrimitive.Root>
    );
}

function SelectValue({ className, ...props }: SelectPrimitive.Value.Props) {
    return (
        <SelectPrimitive.Value data-slot="select-value" className={cn('flex flex-1 text-left', className)} {...props} />
    );
}

function SelectTrigger({ className, children, ...props }: SelectPrimitive.Trigger.Props) {
    return (
        <SelectPrimitive.Trigger
            data-slot="select-trigger"
            {...props}
            render={
                <button
                    type="button"
                    className={cn(
                        'flex h-9 w-full cursor-pointer items-center justify-between gap-2 overflow-hidden rounded-md border border-input bg-card px-3 py-2 text-xs whitespace-nowrap shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none select-none focus-visible:border-foreground/40 focus-visible:ring-2 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50',
                        className,
                    )}
                >
                    {children}
                    <SelectPrimitive.Icon
                        render={
                            <ChevronDownIcon className="pointer-events-none size-4 text-muted-foreground opacity-70" />
                        }
                    />
                </button>
            }
        />
    );
}

function SelectContent({
    className,
    children,
    side = 'bottom',
    sideOffset = 4,
    align = 'start',
    alignOffset = 0,
    ...props
}: SelectPrimitive.Popup.Props &
    Pick<SelectPrimitive.Positioner.Props, 'align' | 'alignOffset' | 'side' | 'sideOffset'>) {
    return (
        <SelectPrimitive.Portal>
            <SelectPrimitive.Positioner
                side={side}
                sideOffset={sideOffset}
                align={align}
                alignOffset={alignOffset}
                className="isolate z-50"
            >
                <SelectPrimitive.Popup
                    data-slot="select-content"
                    className={cn(
                        'relative isolate z-50 max-h-(--available-height) w-(--anchor-width) min-w-[165px] origin-(--transform-origin) overflow-x-hidden overflow-y-auto rounded-xl border border-border/80 bg-popover p-1 text-popover-foreground shadow-[0_0_0_0.5px_rgba(0,0,0,0.04),0_2px_4px_-1px_rgba(0,0,0,0.05),0_12px_28px_-6px_rgba(0,0,0,0.14)] duration-150 ease-out data-[side=bottom]:slide-in-from-top-2 data-[side=top]:slide-in-from-bottom-2 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95',
                        className,
                    )}
                    {...props}
                >
                    <SelectPrimitive.List>{children}</SelectPrimitive.List>
                </SelectPrimitive.Popup>
            </SelectPrimitive.Positioner>
        </SelectPrimitive.Portal>
    );
}

function SelectItem({ className, children, ...props }: SelectPrimitive.Item.Props) {
    return (
        <SelectPrimitive.Item
            data-slot="select-item"
            className={cn(
                "relative flex w-full cursor-pointer items-center gap-2 rounded-lg py-1.5 pr-8 pl-2.5 text-xs text-foreground outline-none select-none focus:bg-accent/70 focus:text-accent-foreground data-disabled:pointer-events-none data-disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-3.5",
                className,
            )}
            {...props}
        >
            <SelectPrimitive.ItemText className="flex flex-1 shrink-0 gap-2 whitespace-nowrap">
                {children}
            </SelectPrimitive.ItemText>
            <SelectPrimitive.ItemIndicator
                render={
                    <span className="pointer-events-none absolute right-2 flex size-4 items-center justify-center" />
                }
            >
                <CheckIcon className="pointer-events-none" />
            </SelectPrimitive.ItemIndicator>
        </SelectPrimitive.Item>
    );
}

export { Select, SelectValue, SelectTrigger, SelectContent, SelectItem };
