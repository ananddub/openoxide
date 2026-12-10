import type { LucideIcon } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { cn } from '../../lib/utils';

export interface Brand {
    /** Slug on thesvg.org. */
    slug?: string;
    /** Bundled image, preferred over the remote one. */
    src?: string;
    /** thesvg.org also has a `dark.svg` made for dark surfaces. */
    dark?: boolean;
    /** Single-colour mark with no dark variant, turned white on dark surfaces. */
    mono?: boolean;
    /** Shown when there is no logo or it can't load. */
    fallback: LucideIcon;
}

/** A brand logo from the bundle or thesvg.org, falling back to a Lucide icon. */
export function BrandIcon({ brand, className }: { brand: Brand; className?: string }) {
    const [failed, setFailed] = useState(false);
    const size = cn('size-4 shrink-0', className);
    const src = brand.src ?? (brand.slug ? `https://thesvg.org/icons/${brand.slug}/default.svg` : undefined);
    if (!src || failed) return <brand.fallback className={cn(size, 'text-muted-foreground')} />;

    const image = (url: string, extra?: string | false) => (
        <img
            src={url}
            alt=""
            loading="lazy"
            referrerPolicy="no-referrer"
            onError={() => setFailed(true)}
            className={cn(size, 'object-contain', extra)}
        />
    );
    if (brand.dark && brand.slug && !brand.src) {
        return (
            <>
                {image(src, 'dark:hidden')}
                {image(`https://thesvg.org/icons/${brand.slug}/dark.svg`, 'hidden dark:block')}
            </>
        );
    }
    return image(src, brand.mono && 'dark:brightness-0 dark:invert');
}

/** An icon beside a label, for dropdown triggers and items. */
export function IconLabel({ icon, children }: { icon: ReactNode; children: ReactNode }) {
    return (
        <span className="flex min-w-0 items-center gap-2">
            {icon}
            <span className="truncate">{children}</span>
        </span>
    );
}
