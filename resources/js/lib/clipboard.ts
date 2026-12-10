import { toast } from './toast';

/** Copies text, reporting a blocked or unavailable clipboard instead of throwing. */
export async function copyText(text: string): Promise<boolean> {
    try {
        await navigator.clipboard.writeText(text);
        return true;
    } catch {
        toast.error('Could not copy to clipboard');
        return false;
    }
}
