// The terminal, code editor and flow canvas carry the heaviest dependencies, so they load on first use.
import { Component, type ComponentProps, lazy, type ReactNode, Suspense, useEffect, useState } from 'react';
import { cn } from '../lib/utils';

const Terminal = lazy(() => import('./ServerTerminalModal').then((m) => ({ default: m.ServerTerminalModal })));
const Editor = lazy(() => import('./YamlCodeEditor').then((m) => ({ default: m.YamlCodeEditor })));
const Canvas = lazy(() => import('./services/ArchitectureCanvas').then((m) => ({ default: m.ArchitectureCanvas })));

export function ServerTerminalModal(props: ComponentProps<typeof Terminal>) {
    // Stay mounted after the first open so the sheet can slide closed.
    const [opened, setOpened] = useState(false);
    // Warm the chunk once the page settles so the first open doesn't wait on it and slides in like every later one.
    useEffect(() => {
        const timer = window.setTimeout(() => void import('./ServerTerminalModal'), 1500);
        return () => window.clearTimeout(timer);
    }, []);
    if (props.server && !opened) setOpened(true);
    if (!opened) return null;

    return (
        <Deferred>
            <Terminal {...props} />
        </Deferred>
    );
}

export function YamlCodeEditor(props: ComponentProps<typeof Editor>) {
    return (
        <Deferred fallback={<div className={cn('h-full min-h-[450px] w-full bg-card', props.className)} />}>
            <Editor {...props} />
        </Deferred>
    );
}

export function ArchitectureCanvas(props: ComponentProps<typeof Canvas>) {
    return (
        <Deferred fallback={<div className={props.wrapperClassName ?? 'h-[calc(100dvh_-_240px)] min-h-[420px]'} />}>
            <Canvas {...props} />
        </Deferred>
    );
}

/** A chunk can vanish under an open tab when the panel updates itself, so a failed load offers a reload. */
class Deferred extends Component<{ children: ReactNode; fallback?: ReactNode }, { failed: boolean }> {
    state = { failed: false };

    static getDerivedStateFromError() {
        return { failed: true };
    }

    render() {
        if (this.state.failed) {
            return (
                <button type="button" className="p-4 text-sm underline" onClick={() => window.location.reload()}>
                    This view failed to load. Reload the page.
                </button>
            );
        }
        return <Suspense fallback={this.props.fallback ?? null}>{this.props.children}</Suspense>;
    }
}
