import { Cloud, HardDrive } from 'lucide-react';
import { BrandIcon, type Brand } from './BrandIcon';

const AWS: Brand = { slug: 'amazon-web-services', dark: true, fallback: Cloud };
const CLOUDFLARE: Brand = { slug: 'cloudflare', fallback: Cloud };

/** Logos for S3-compatible storage providers, keyed by the stored provider id. */
export const DESTINATION_BRANDS: Record<string, Brand> = {
    aws: AWS,
    s3: AWS,
    r2: CLOUDFLARE,
    cloudflare: CLOUDFLARE,
    minio: { slug: 'minio', fallback: HardDrive },
    digitalocean: { slug: 'digitalocean', fallback: Cloud },
    wasabi: { slug: 'wasabi', fallback: Cloud },
    backblaze: { slug: 'backblaze', fallback: Cloud },
};

export const destinationBrand = (provider?: string | null): Brand =>
    (provider && DESTINATION_BRANDS[provider]) || { fallback: HardDrive };

export function DestinationIcon({ provider, className }: { provider?: string | null; className?: string }) {
    return <BrandIcon brand={destinationBrand(provider)} className={className} />;
}
