import { toast } from './toast';

/** `navigator.clipboard` only exists in secure contexts (HTTPS/localhost), so plain-HTTP origins need the legacy path. */
function legacyCopy(text: string): boolean {
    // Mount inside an open dialog so its focus trap doesn't steal focus from the textarea.
    const host = (document.activeElement as HTMLElement | null)?.closest('[role="dialog"]') ?? document.body;
    const previous = document.activeElement as HTMLElement | null;
    const textarea = document.createElement('textarea');
    textarea.value = text;
    textarea.setAttribute('readonly', '');
    textarea.style.cssText = 'position:fixed;top:0;left:-9999px;opacity:0;';
    host.appendChild(textarea);
    textarea.focus();
    textarea.select();
    textarea.setSelectionRange(0, text.length);
    try {
        return document.execCommand('copy');
    } catch {
        return false;
    } finally {
        host.removeChild(textarea);
        previous?.focus?.();
    }
}

/** Copies text; returns false when every method is blocked. */
export async function writeClipboard(text: string): Promise<boolean> {
    if (window.isSecureContext && navigator.clipboard?.writeText) {
        try {
            await navigator.clipboard.writeText(text);
            return true;
        } catch {
            // fall through to the legacy path
        }
    }
    return legacyCopy(text);
}

/** Copies text, toasting an error instead of throwing when the clipboard is unavailable. */
export async function copyText(text: string): Promise<boolean> {
    const ok = await writeClipboard(text);
    if (!ok) toast.error('Could not copy to clipboard');
    return ok;
}
