import { type UIEvent, useCallback, useRef } from 'react';

/** Keeps a log scroller on its newest line until the reader scrolls up. */
export function useStickToBottom(content: unknown) {
    const node = useRef<HTMLElement | null>(null);
    const pinned = useRef(true);

    // A new callback per `content` makes React re-attach it, so this also runs on every new line.
    const ref = useCallback(
        (element: HTMLElement | null) => {
            if (!element) return;
            if (node.current !== element) pinned.current = true;
            node.current = element;
            if (pinned.current) element.scrollTop = element.scrollHeight;
        },
        [content],
    );

    const onScroll = useCallback((event: UIEvent<HTMLElement>) => {
        const { scrollHeight, scrollTop, clientHeight } = event.currentTarget;
        pinned.current = scrollHeight - scrollTop - clientHeight <= 8;
    }, []);

    return { ref, onScroll };
}
