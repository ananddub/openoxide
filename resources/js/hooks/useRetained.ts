import { useState } from 'react';

/** Last non-null value, so a sheet keeps its content while it slides closed after its target is cleared. */
export function useRetained<T>(value: T | null | undefined): T | null {
    const [kept, setKept] = useState<T | null>(value ?? null);
    if (value != null && value !== kept) setKept(value);
    return value ?? kept;
}
