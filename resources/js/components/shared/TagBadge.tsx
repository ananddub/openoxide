import type { ReactNode } from 'react';
import { cn } from '../../lib/utils';

interface TagBadgeProps {
    name: string;
    color?: string | null;
    className?: string;
    children?: ReactNode;
}

export function TagBadge({ name, color, className, children }: TagBadgeProps) {
    const activeColor = color || '#3b82f6';
    return (
        <span
            style={{
                backgroundColor: `${activeColor}20`,
                color: activeColor,
                borderColor: `${activeColor}40`,
            }}
            className={cn(
                'inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1 text-xs font-medium transition-all',
                className,
            )}
        >
            <span className="size-2 shrink-0 rounded-full" style={{ backgroundColor: activeColor }} />
            <span>{name}</span>
            {children}
        </span>
    );
}
