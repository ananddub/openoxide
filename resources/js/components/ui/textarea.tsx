import * as React from 'react';
import { cn } from '../../lib/utils';

export const TEXTAREA_SURFACE_CLS =
    'flex w-full rounded-md border border-input bg-card px-3 py-2 text-sm text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] transition-colors duration-150 outline-none placeholder:text-muted-foreground focus:border-foreground/40 focus:ring-2 focus:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50';

function Textarea({ className, ...props }: React.ComponentProps<'textarea'>) {
    return <textarea data-slot="textarea" className={cn(TEXTAREA_SURFACE_CLS, className)} {...props} />;
}

export { Textarea };
