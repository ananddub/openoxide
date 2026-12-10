import { type ComponentType, type ReactNode, useSyncExternalStore } from 'react';

export interface SidebarContext {
    label: string;
    backHref: string;
    items: { id: string; label: string; icon: ComponentType<{ className?: string; strokeWidth?: number }> }[];
    active: string;
    onSelect: (id: string) => void;
}

type Breadcrumbs = { label: string; href?: string; icon?: ReactNode }[];

type PageContextState = (SidebarContext & { breadcrumbs?: Breadcrumbs }) | { breadcrumbs: Breadcrumbs };

let current: PageContextState | null = null;
const listeners = new Set<() => void>();

export function setPageContext(next: PageContextState | null) {
    current = next;
    listeners.forEach((l) => l());
}

export function usePageContext(): PageContextState | null {
    return useSyncExternalStore(
        (cb) => {
            listeners.add(cb);
            return () => listeners.delete(cb);
        },
        () => current,
        () => null,
    );
}
