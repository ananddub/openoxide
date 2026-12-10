import { BitbucketIcon, GiteaIcon, GithubIcon, GitlabIcon } from './BrandLogos';

export { BitbucketIcon, GiteaIcon, GithubIcon, GitlabIcon };

export function GitProviderIcon({ kind, className }: { kind: string; className?: string }) {
    switch (kind.toLowerCase()) {
        case 'gitlab':
            return <GitlabIcon className={className ?? 'size-4.5'} />;
        case 'bitbucket':
            return <BitbucketIcon className={className ?? 'size-4.5'} />;
        case 'gitea':
            return <GiteaIcon className={className ?? 'size-4.5'} />;
        default:
            return <GithubIcon className={className ?? 'size-4.5'} />;
    }
}
