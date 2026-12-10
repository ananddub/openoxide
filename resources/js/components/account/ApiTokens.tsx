import { Check, Copy, KeyRound } from 'lucide-react';
import { type FormEvent, useEffect, useState } from 'react';
import { copyText } from '../../lib/clipboard';
import { csrfToken } from '../../lib/csrfToken';
import { ConfirmDialog } from '../ListKit';
import { Button } from '../ui/button';
import { Input } from '../ui/input';

interface ApiToken {
    id: number;
    name: string;
    prefix: string;
    last_used_at: string | null;
    created_at: string;
}

const endpoint = '/settings/api-tokens';

function headers() {
    return { Accept: 'application/json', 'Content-Type': 'application/json', 'X-XSRF-TOKEN': csrfToken() };
}

export function ApiTokens() {
    const [tokens, setTokens] = useState<ApiToken[]>();
    const [name, setName] = useState('');
    const [issued, setIssued] = useState('');
    const [copied, setCopied] = useState(false);
    const [error, setError] = useState('');
    const [pending, setPending] = useState(false);
    const [revoking, setRevoking] = useState<ApiToken | null>(null);

    useEffect(() => {
        const controller = new AbortController();
        fetch(endpoint, { headers: { Accept: 'application/json' }, cache: 'no-store', signal: controller.signal })
            .then(async (response) => {
                if (!response.ok) throw new Error();
                setTokens(await response.json());
            })
            .catch(() => {
                if (!controller.signal.aborted) setError('Could not load API tokens.');
            });
        return () => controller.abort();
    }, []);

    async function create(event: FormEvent) {
        event.preventDefault();
        setPending(true);
        setError('');
        try {
            const response = await fetch(endpoint, {
                method: 'POST',
                headers: headers(),
                body: JSON.stringify({ name }),
            });
            const body = await response.json();
            if (!response.ok) {
                setError(body.errors?.name?.[0] ?? body.message ?? 'Could not create the token.');
                return;
            }
            setIssued(body.token);
            setCopied(false);
            setName('');
            setTokens((current) => [body.record, ...(current ?? [])]);
        } catch {
            setError('Could not create the token.');
        } finally {
            setPending(false);
        }
    }

    async function revoke(token: ApiToken) {
        setRevoking(null);
        setError('');
        const response = await fetch(`${endpoint}/${token.id}`, { method: 'DELETE', headers: headers() });
        if (!response.ok && response.status !== 404) {
            setError('Could not revoke the token.');
            return;
        }
        setTokens((current) => current?.filter((item) => item.id !== token.id));
        if (issued.startsWith(token.prefix)) setIssued('');
    }

    return (
        <section className="rounded-xl border bg-card">
            <div className="px-4 py-3.5">
                <h3 className="text-[13px] font-medium">API tokens</h3>
                <p className="mt-0.5 text-xs text-muted-foreground">
                    Send as <code className="font-mono">Authorization: Bearer &lt;token&gt;</code> to{' '}
                    <code className="font-mono">/api/v1</code>. A token can do what you can.
                </p>
                <form onSubmit={create} className="mt-3 flex flex-wrap gap-2">
                    <Input
                        aria-label="Token name"
                        placeholder="Token name, e.g. CI"
                        required
                        maxLength={80}
                        value={name}
                        onChange={(e) => setName(e.target.value)}
                        className="min-w-0 flex-1"
                    />
                    <Button type="submit" size="sm" className="h-9" disabled={pending || !name.trim()}>
                        Create token
                    </Button>
                </form>
                {issued && (
                    <div className="mt-3 rounded-lg border border-warning-border bg-warning-bg p-3">
                        <p className="text-xs font-medium text-warning">Copy it now. It is not shown again.</p>
                        <div className="mt-2 flex items-center gap-2">
                            <code data-testid="issued-token" className="min-w-0 flex-1 font-mono text-xs break-all">
                                {issued}
                            </code>
                            <Button
                                type="button"
                                variant="outline"
                                size="sm"
                                onClick={async () => setCopied(await copyText(issued))}
                            >
                                {copied ? <Check /> : <Copy />}
                                {copied ? 'Copied' : 'Copy'}
                            </Button>
                            <Button type="button" variant="ghost" size="sm" onClick={() => setIssued('')}>
                                Done
                            </Button>
                        </div>
                    </div>
                )}
                {error && (
                    <p role="alert" className="mt-2 text-xs text-destructive">
                        {error}
                    </p>
                )}
            </div>
            {tokens?.length === 0 && <p className="border-t px-4 py-3 text-xs text-muted-foreground">No tokens yet.</p>}
            {tokens && tokens.length > 0 && (
                <ul className="divide-y border-t">
                    {tokens.map((token) => (
                        <li key={token.id} className="flex flex-wrap items-center gap-3 px-4 py-3">
                            <KeyRound className="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
                            <div className="min-w-0 grow">
                                <p className="truncate text-[13px] font-medium">{token.name}</p>
                                <p className="mt-0.5 text-xs text-muted-foreground">
                                    <code className="font-mono">{token.prefix}…</code>
                                    {' · Created '}
                                    {new Date(token.created_at).toLocaleDateString()}
                                    {' · '}
                                    {token.last_used_at
                                        ? `Last used ${new Date(token.last_used_at).toLocaleString()}`
                                        : 'Never used'}
                                </p>
                            </div>
                            <Button
                                type="button"
                                variant="ghost"
                                size="sm"
                                aria-label={`Revoke token ${token.name}`}
                                onClick={() => setRevoking(token)}
                            >
                                Revoke
                            </Button>
                        </li>
                    ))}
                </ul>
            )}
            <ConfirmDialog
                open={!!revoking}
                onClose={() => setRevoking(null)}
                onConfirm={() => revoking && void revoke(revoking)}
                title={`Revoke "${revoking?.name}"?`}
                description="Clients using this token stop working immediately."
                confirmLabel="Revoke"
            />
        </section>
    );
}
