import { Check, Copy } from 'lucide-react';
import { useState } from 'react';
import { copyText } from '../../lib/clipboard';
import cloudflare from '../../assets/brands/dns-cloudflare.svg';
import hostinger from '../../assets/brands/dns-hostinger.svg';
import infomaniak from '../../assets/brands/dns-infomaniak.svg';
import ovh from '../../assets/brands/dns-ovh.svg';
import porkbun from '../../assets/brands/dns-porkbun.svg';
import route53 from '../../assets/brands/dns-route53.svg';
import spaceship from '../../assets/brands/dns-spaceship.svg';

export interface DnsProvider {
    id: number;
    name: string;
    provider_type: string;
    zones_count?: number;
    last_test_status?: string | null;
    created_at?: string | null;
    updated_at?: string | null;
}

export interface DnsZone {
    id: number;
    name: string;
    zone_id: string;
    last_synced_at?: string | null;
    records_count?: number;
}

type Field = { key: string; label: string; secret?: boolean };

export const DNS_PROVIDERS: { value: string; label: string; fields: Field[] }[] = [
    { value: 'CLOUDFLARE', label: 'Cloudflare', fields: [{ key: 'apiToken', label: 'API Token', secret: true }] },
    {
        value: 'ROUTE53',
        label: 'AWS Route 53',
        fields: [
            { key: 'accessKeyId', label: 'Access Key ID' },
            { key: 'secretAccessKey', label: 'Secret Access Key', secret: true },
        ],
    },
    { value: 'HOSTINGER', label: 'Hostinger', fields: [{ key: 'apiToken', label: 'API Token', secret: true }] },
    {
        value: 'PORKBUN',
        label: 'Porkbun',
        fields: [
            { key: 'apiKey', label: 'API Key' },
            { key: 'secretApiKey', label: 'Secret API Key', secret: true },
        ],
    },
    { value: 'INFOMANIAK', label: 'Infomaniak', fields: [{ key: 'apiToken', label: 'API Token', secret: true }] },
    {
        value: 'OVH',
        label: 'OVHcloud',
        fields: [
            { key: 'applicationKey', label: 'Application Key' },
            { key: 'applicationSecret', label: 'Application Secret', secret: true },
            { key: 'consumerKey', label: 'Consumer Key', secret: true },
        ],
    },
    {
        value: 'SPACESHIP',
        label: 'Spaceship',
        fields: [
            { key: 'apiKey', label: 'API Key' },
            { key: 'apiSecret', label: 'API Secret', secret: true },
        ],
    },
];

export const OVH_REGIONS = [
    { value: 'ovh-eu', label: 'OVH Europe' },
    { value: 'ovh-ca', label: 'OVH Canada' },
    { value: 'ovh-us', label: 'OVH US' },
    { value: 'kimsufi-eu', label: 'Kimsufi Europe' },
    { value: 'kimsufi-ca', label: 'Kimsufi Canada' },
    { value: 'soyoustart-eu', label: 'So you Start Europe' },
    { value: 'soyoustart-ca', label: 'So you Start Canada' },
];

export const providerLabel = (type: string) => DNS_PROVIDERS.find((p) => p.value === type)?.label ?? type;

export const inputClass =
    'h-9 w-full rounded-md border border-input bg-card px-3 font-mono text-sm text-foreground focus:border-ring focus:outline-none';

const LOGOS: Record<string, string> = {
    CLOUDFLARE: cloudflare,
    ROUTE53: route53,
    HOSTINGER: hostinger,
    PORKBUN: porkbun,
    INFOMANIAK: infomaniak,
    OVH: ovh,
    SPACESHIP: spaceship,
};

export const ProviderLogo = ({ type }: { type: string }) => <img src={LOGOS[type]} alt="" className="size-4" />;

/** Providers as dropdown options, each with its logo. */
export const DNS_PROVIDER_OPTIONS = DNS_PROVIDERS.map((p) => ({
    value: p.value,
    label: p.label,
    icon: LOGOS[p.value] ? <ProviderLogo type={p.value} /> : undefined,
}));

export const SETUP_GUIDES: Record<string, { text: string; url?: string; scopes?: string[] }> = {
    CLOUDFLARE: {
        text: 'Create a scoped API token instead of using the Global API Key.',
        url: 'https://dash.cloudflare.com/profile/api-tokens',
        scopes: ['Zone → DNS → Edit'],
    },
    ROUTE53: {
        text: 'Use a dedicated IAM user and avoid root account credentials.',
        scopes: ['route53:ListHostedZones', 'route53:ListResourceRecordSets', 'route53:ChangeResourceRecordSets'],
    },
    HOSTINGER: {
        text: 'Generate an API token in hPanel under Advanced → API tokens.',
        url: 'https://hpanel.hostinger.com',
    },
    PORKBUN: {
        text: 'Create an API key pair and enable API access on each domain to manage.',
        url: 'https://porkbun.com/account/api',
    },
    INFOMANIAK: {
        text: 'Create an API token with these scopes.',
        url: 'https://manager.infomaniak.com',
        scopes: ['domain:read', 'dns:read', 'dns:write'],
    },
    OVH: {
        text: 'Create all three keys together. Grant /domain/zone itself, as /domain/zone/* does not cover listing.',
        url: 'https://api.ovh.com/createToken',
        scopes: [
            'GET /domain/zone',
            'GET /domain/zone/*',
            'POST /domain/zone/*',
            'PUT /domain/zone/*',
            'DELETE /domain/zone/*',
        ],
    },
    SPACESHIP: {
        text: 'Generate an API key and secret in the API Manager (separate from your login).',
        url: 'https://www.spaceship.com/application/api-manager/',
    },
};

export function CopyValue({ value }: { value: string }) {
    const [copied, setCopied] = useState(false);

    return (
        <button
            type="button"
            title="Copy"
            aria-label={`Copy ${value}`}
            onClick={(event) => {
                event.stopPropagation();
                void copyText(value).then((ok) => {
                    if (!ok) return;
                    setCopied(true);
                    setTimeout(() => setCopied(false), 1400);
                });
            }}
            className={`inline-flex size-5 shrink-0 cursor-pointer items-center justify-center rounded text-muted-foreground transition-opacity hover:text-foreground focus-visible:opacity-100 group-hover/row:opacity-100 ${
                copied ? 'opacity-100' : 'opacity-0'
            }`}
        >
            {copied ? <Check className="size-3" /> : <Copy className="size-3" />}
        </button>
    );
}
