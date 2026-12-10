import { useCallback, useEffect, useRef } from 'react';

interface StreamHandlers {
    events: Record<string, (event: MessageEvent<string>) => void>;
    onError?: () => void;
}

/** Holds one server-sent event stream, closed on error, on reopen, and on unmount. */
export function useEventSource() {
    const source = useRef<EventSource | null>(null);

    const close = useCallback(() => {
        source.current?.close();
        source.current = null;
    }, []);

    const open = useCallback(
        (url: string, { events, onError }: StreamHandlers) => {
            close();
            const stream = new EventSource(url);
            source.current = stream;
            for (const [name, handler] of Object.entries(events)) {
                stream.addEventListener(name, (event) => handler(event as MessageEvent<string>));
            }
            stream.onerror = () => {
                close();
                onError?.();
            };
        },
        [close],
    );

    useEffect(() => close, [close]);

    return { open, close };
}
