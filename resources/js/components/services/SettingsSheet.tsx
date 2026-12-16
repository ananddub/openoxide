import { ChevronRight } from 'lucide-react';
import { type ComponentType, type ReactNode, useState } from 'react';
import { cn } from '../../lib/utils';
import { Sheet, SheetContent, SheetDescription, SheetFooter, SheetHeader, SheetTitle } from '../ui/sheet';

interface SettingsSheetProps {
    title: string;
    description?: ReactNode;
    icon?: ReactNode;
    defaultOpen?: boolean;
    open?: boolean;
    meta?: ReactNode;
    footer?: ReactNode;
    footerLeft?: ReactNode;
    onOpenChange?: (open: boolean) => void;
    contentClassName?: string;
    children: ReactNode;
}

export function SettingsSheet({
    title,
    description,
    icon,
    defaultOpen = false,
    open: openProp,
    meta,
    footer,
    footerLeft,
    onOpenChange,
    contentClassName,
    children,
}: SettingsSheetProps) {
    const controlled = openProp !== undefined;
    const [uncontrolledOpen, setUncontrolledOpen] = useState(defaultOpen);
    const open = controlled ? openProp : uncontrolledOpen;
    const setSheetOpen = (next: boolean) => {
        if (!controlled) setUncontrolledOpen(next);
        onOpenChange?.(next);
    };

    return (
        <>
            {!controlled && (
                <div
                    role="button"
                    tabIndex={0}
                    onClick={() => setSheetOpen(true)}
                    onKeyDown={(event) => {
                        if (event.key === 'Enter' || event.key === ' ') {
                            event.preventDefault();
                            setSheetOpen(true);
                        }
                    }}
                    className={cn(
                        'group flex w-full cursor-pointer items-center gap-3 border-t border-border px-5 py-3.5 text-left transition-colors first:border-t-0 hover:bg-muted/30 focus-visible:ring-1 focus-visible:ring-ring focus-visible:outline-none',
                        open && 'bg-muted/30',
                    )}
                >
                    {icon && <span className="shrink-0 text-primary">{icon}</span>}
                    <span className="flex min-w-0 flex-col">
                        <span className="truncate text-sm font-medium text-foreground">{title}</span>
                        {description && <span className="truncate text-xs text-muted-foreground">{description}</span>}
                    </span>
                    <span className="ml-auto flex shrink-0 items-center gap-2">
                        {meta && (
                            <span
                                onClick={(event) => event.stopPropagation()}
                                onKeyDown={(event) => event.stopPropagation()}
                            >
                                {meta}
                            </span>
                        )}
                        <ChevronRight className="size-4 shrink-0 text-muted-foreground/50 transition-transform group-hover:translate-x-0.5" />
                    </span>
                </div>
            )}

            <Sheet open={open} onOpenChange={setSheetOpen}>
                <SheetContent side="right" className={cn('gap-0 p-0', contentClassName)}>
                    <SheetHeader className="pr-14">
                        <SheetTitle>{title}</SheetTitle>
                        {description && <SheetDescription>{description}</SheetDescription>}
                    </SheetHeader>
                    <div className="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-6 py-6">{children}</div>
                    {footer && (
                        <SheetFooter className="justify-between">
                            <div>{footerLeft}</div>
                            <div className="flex items-center gap-3">{footer}</div>
                        </SheetFooter>
                    )}
                </SheetContent>
            </Sheet>
        </>
    );
}

export function SheetGroup({
    title,
    description,
    className,
    divider = true,
    children,
}: {
    title: string;
    description?: string;
    className?: string;
    divider?: boolean;
    children: ReactNode;
}) {
    return (
        <section className={cn('flex flex-col', divider ? 'gap-5' : 'gap-4', className)}>
            <div className={cn('flex flex-col gap-1', divider && 'border-b border-border pb-3')}>
                <h4 className="text-xs font-semibold tracking-wider text-muted-foreground uppercase">{title}</h4>
                {description && <p className="text-[13px] leading-snug text-muted-foreground">{description}</p>}
            </div>
            {children}
        </section>
    );
}

export function SheetField({
    label,
    hint,
    children,
    className,
}: {
    label: string;
    hint?: string;
    children: ReactNode;
    className?: string;
}) {
    return (
        <label className={cn('flex flex-col gap-1.5', className)}>
            <span className="text-xs font-semibold text-foreground">{label}</span>
            {children}
            {hint && <span className="text-[13px] leading-snug text-muted-foreground">{hint}</span>}
        </label>
    );
}

export function SheetNote({ icon, children }: { icon?: ReactNode; children: ReactNode }) {
    return (
        <div className="flex items-start gap-2.5 rounded-lg border border-border/70 bg-muted/30 px-3.5 py-2.5 text-xs text-muted-foreground">
            {icon && <span className="mt-0.5 shrink-0 text-primary">{icon}</span>}
            <span>{children}</span>
        </div>
    );
}

export function ListEmpty({
    icon: Icon,
    title,
    description,
    action,
}: {
    icon: ComponentType<{ className?: string }>;
    title: string;
    description: string;
    action?: ReactNode;
}) {
    return (
        <div className="flex flex-col items-center justify-center rounded-xl border border-border bg-card p-12 text-center">
            <Icon className="mb-4 size-10 text-muted-foreground/40" />
            <h3 className="mb-2 text-xl font-semibold tracking-[-0.01em] text-foreground">{title}</h3>
            <p className="mx-auto max-w-sm text-sm leading-relaxed text-muted-foreground">{description}</p>
            {action && <div className="mt-4">{action}</div>}
        </div>
    );
}
