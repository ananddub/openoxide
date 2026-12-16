import { Package } from 'lucide-react';
import dockerLogo from '../../assets/brands/docker.svg';
import { type Brand, BrandIcon } from './BrandIcon';

const REGISTRY_BRANDS: [RegExp, Brand][] = [
    [/docker\.io|docker\.com|registry-1/, { src: dockerLogo, fallback: Package }],
    [/ghcr\.io|github/, { slug: 'github', dark: true, fallback: Package }],
    [/gitlab/, { slug: 'gitlab', fallback: Package }],
    [/\.ecr\.|amazonaws|public\.ecr\.aws/, { slug: 'amazon-web-services', dark: true, fallback: Package }],
    [/gcr\.io|pkg\.dev|google/, { slug: 'google-cloud', fallback: Package }],
    [/azurecr|azure/, { slug: 'microsoft-azure', fallback: Package }],
    [/quay\.io/, { slug: 'quay', fallback: Package }],
    [/harbor/, { slug: 'harbor', fallback: Package }],
    [/gitea|codeberg/, { slug: 'gitea', fallback: Package }],
    [/bitbucket/, { slug: 'bitbucket', fallback: Package }],
    [/digitalocean/, { slug: 'digitalocean', fallback: Package }],
    [/jfrog|artifactory/, { slug: 'jfrog', fallback: Package }],
];

/** Docker whale is the default for plain or unknown registry hosts. */
export const registryBrand = (url?: string | null): Brand => {
    const u = (url ?? '').trim().toLowerCase();
    if (!u) return { src: dockerLogo, fallback: Package };
    return REGISTRY_BRANDS.find(([re]) => re.test(u))?.[1] ?? { src: dockerLogo, fallback: Package };
};

export function RegistryIcon({ url, className }: { url?: string | null; className?: string }) {
    return <BrandIcon brand={registryBrand(url)} className={className} />;
}
