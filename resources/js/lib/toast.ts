import { toast as sonnerToast } from 'sonner';

type ToastMethod = typeof sonnerToast.success;

let nextToastId = 0;

function toastClass(id: string | number) {
    return `app-toast-${typeof id}-${encodeURIComponent(id)}`;
}

function identifyToast(notify: ToastMethod): ToastMethod {
    return (message, options) => {
        const id = options?.id ?? `app-toast-${++nextToastId}`;
        return notify(message, {
            ...options,
            id,
            className: [options?.className, toastClass(id)].filter(Boolean).join(' '),
        });
    };
}

export const toast = {
    error: identifyToast(sonnerToast.error),
    success: identifyToast(sonnerToast.success),
    info: identifyToast(sonnerToast.info),
};

export function dismissToast(element: Element) {
    const activeToast = sonnerToast.getToasts().find(({ id }) => element.classList.contains(toastClass(id)));
    if (activeToast) {
        sonnerToast.dismiss(activeToast.id);
    }
}
