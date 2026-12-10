/** Reads `message` from an `ApiError` response body. */
export function errorMessage(body: unknown): string | null {
    try {
        const parsed: unknown = typeof body === 'string' ? JSON.parse(body) : body;
        const message = (parsed as { message?: unknown } | null)?.message;
        return typeof message === 'string' ? message : null;
    } catch {
        return null;
    }
}
