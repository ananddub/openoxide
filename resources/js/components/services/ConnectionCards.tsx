import { useHttp } from '@inertiajs/react';
import { useState } from 'react';
import { databaseConnection } from '../../lib/databaseUrl';
import { fetchServiceSecrets } from '../../lib/serviceSecrets';
import { toast } from '../../lib/toast';
import { Button } from '../ui/button';
import { SecretCredential } from './ConfigSheets';
import type { ServerItem, ServiceDetail } from './types';

export function DatabaseConnectionCard({ service, servers }: { service: ServiceDetail; servers: ServerItem[] }) {
    const { externalUrl } = databaseConnection(service, servers);
    const urlWithPassword = (key: 'internalUrl' | 'externalUrl') => async () => {
        const password = service.has_db_password ? (await fetchServiceSecrets(service.id)).db_password : '';
        return databaseConnection(service, servers, password)[key] ?? '';
    };

    return (
        <section className="flex flex-col gap-3">
            <h2 className="text-sm font-medium text-foreground">Connection string</h2>
            <SecretCredential
                label="Internal (apps on the same Docker network)"
                load={urlWithPassword('internalUrl')}
            />
            {externalUrl ? (
                <SecretCredential label="External" load={urlWithPassword('externalUrl')} />
            ) : (
                <p className="text-xs text-muted-foreground">
                    Set a server and an external port in Credentials to get a public connection string.
                </p>
            )}
        </section>
    );
}

export function WebhookCard({ service }: { service: ServiceDetail }) {
    const http = useHttp<Record<string, never>, { token: string }>({});
    const [secret, setSecret] = useState<string | null>(null);
    const host = service.source_type?.toLowerCase();
    const endpoint = ['github', 'gitlab', 'gitea', 'bitbucket'].includes(host ?? '')
        ? host
        : '<github|gitlab|gitea|bitbucket>';

    const generate = () =>
        http.post(`/services/${service.id}/webhook/rotate`, {
            onSuccess: ({ token }) => setSecret(token),
            onError: () => toast.error('Could not generate a webhook secret'),
            onHttpException: () => {
                toast.error('Could not generate a webhook secret');
            },
        });

    return (
        <section className="flex flex-col gap-3 rounded-lg border p-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-0">
                    <h2 className="text-sm font-medium text-foreground">Deploy webhook</h2>
                    <p className="text-xs text-muted-foreground">
                        Add this URL and secret as a push webhook on your Git host to deploy on every push to{' '}
                        {service.branch}.
                    </p>
                </div>
                <Button type="button" variant="outline" size="sm" onClick={generate} disabled={http.processing}>
                    {service.has_webhook_token || secret ? 'Rotate secret' : 'Generate secret'}
                </Button>
            </div>
            <code className="rounded-lg border border-border bg-card px-3 py-2 font-mono text-xs break-all text-foreground select-all">
                {`${window.location.origin}/webhooks/${endpoint}`}
            </code>
            {!service.auto_deploy && (
                <p className="text-xs text-muted-foreground">Auto deploy is off, so pushes are ignored.</p>
            )}
            {secret ? (
                <>
                    <SecretCredential label="Webhook secret" value={secret} />
                    <p className="text-xs text-muted-foreground">Copy it now. It is not shown again.</p>
                </>
            ) : (
                service.has_webhook_token && (
                    <p className="text-xs text-muted-foreground">A secret is set. Rotate it to see a new one.</p>
                )
            )}
        </section>
    );
}
