export function FormErrors({ errors }: { errors: Partial<Record<string, string>> }) {
    const messages = Object.values(errors);
    if (messages.length === 0) return null;

    return (
        <p role="alert" className="border-t bg-red-500/10 px-6 py-2.5 text-xs text-red-700 dark:text-red-400">
            {messages.join(' · ')}
        </p>
    );
}
