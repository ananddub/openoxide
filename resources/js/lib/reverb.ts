/** The server shares the key with the page, so one prebuilt bundle works for every install. */
function sharedKey(): string | undefined {
    if (typeof document === 'undefined') return undefined;
    const page = document.querySelector('script[data-page]')?.textContent;
    return page
        ? (JSON.parse(page) as { props: { reverbKey?: string | null } }).props.reverbKey || undefined
        : undefined;
}

export const reverbKey = sharedKey() ?? (import.meta.env.VITE_REVERB_APP_KEY as string | undefined);

export const echoEnabled = Boolean(reverbKey);
