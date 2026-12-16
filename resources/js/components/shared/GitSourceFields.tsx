import { Link } from '@inertiajs/react';
import { BookMarked, GitBranch, Globe, KeyRound, Lock, type LucideIcon } from 'lucide-react';
import { type ReactNode, useEffect, useState } from 'react';
import { cn } from '../../lib/utils';
import { Input } from '../ui/input';
import { SearchSelect, type SearchSelectOption } from '../ui/search-select';
import { iconOption } from './OptionIcons';
import { gitProviderOption, sshKeyOption } from './ResourceIcons';

export type GitProviderOption = {
    id: number;
    name: string;
    provider_type: string;
    account_login?: string | null;
    account_avatar_url?: string | null;
    account_url?: string | null;
    account_type?: string | null;
};

export type SshKeyItem = {
    id: number;
    name: string;
    key_type?: string | null;
    fingerprint?: string | null;
};

type Repository = {
    full_name: string;
    clone_url: string;
    default_branch: string;
    private: boolean;
    avatar_url?: string | null;
};

/** The owner or organization avatar, falling back to a Lucide icon when missing or broken. */
function OwnerAvatar({ url, fallback: Fallback }: { url?: string | null; fallback: LucideIcon }) {
    const [failed, setFailed] = useState(false);
    if (!url || failed) return <Fallback className="text-muted-foreground" />;
    return (
        <img
            src={url}
            alt=""
            loading="lazy"
            referrerPolicy="no-referrer"
            className="size-4 rounded-full object-cover"
            onError={() => setFailed(true)}
        />
    );
}

type Listing<T> = { items: T[]; error: string | null; loading: boolean };

function useListing<T>(url: string | null): Listing<T> {
    const [state, setState] = useState<Listing<T> & { url: string | null }>({
        url: null,
        items: [],
        error: null,
        loading: false,
    });

    useEffect(() => {
        if (!url) return;
        const abort = new AbortController();
        const done = (items: T[], error: string | null) => {
            if (!abort.signal.aborted) setState({ url, items, error, loading: false });
        };

        fetch(url, {
            headers: { Accept: 'application/json' },
            signal: abort.signal,
        })
            .then(async (response) => {
                if (!response.ok) return done([], `Could not load the list (HTTP ${response.status}).`);
                const body = (await response.json()) as {
                    items: T[];
                    error: string | null;
                };
                done(body.items, body.error);
            })
            .catch(() => done([], 'Could not load the list. Check your connection.'));

        return () => abort.abort();
    }, [url]);

    // Results for a previous URL are never shown against the current one.
    if (url !== state.url) return { items: [], error: null, loading: !!url };
    return state;
}

const PROVIDER_NAMES: Record<string, string> = {
    github: 'GitHub',
    gitlab: 'GitLab',
    gitea: 'Gitea',
    bitbucket: 'Bitbucket',
};

/** The `git@host:path` spelling of an HTTPS clone URL. */
const sshForm = (url: string) => url.replace(/^https?:\/\/([^/]+)\//, 'git@$1:');

const normalizeRepo = (url: string) =>
    url
        .trim()
        .replace(/\/+$/, '')
        .replace(/\.git$/, '')
        .toLowerCase();

function Field({ label, className, children }: { label: string; className?: string; children: ReactNode }) {
    return (
        <div className={cn('flex min-w-0 flex-col gap-1.5', className)}>
            <span className="text-xs font-semibold text-foreground">{label}</span>
            {children}
        </div>
    );
}

function CustomGitFields({
    repoUrl,
    branch,
    onRepoChange,
    onBranchChange,
    sshKeys,
    sshKeyId,
    onSshKeyChange,
}: {
    repoUrl: string;
    branch: string;
    onRepoChange: (url: string) => void;
    onBranchChange: (branch: string) => void;
    sshKeys: SshKeyItem[];
    sshKeyId: string;
    onSshKeyChange: (id: string) => void;
}) {
    return (
        <div className="flex flex-col gap-4">
            <div className="grid gap-4 sm:grid-cols-[2fr_1fr]">
                <Field label="Repository URL">
                    <Input
                        aria-label="Repository URL"
                        placeholder="https://host/org/repo.git or git@host:org/repo.git"
                        value={repoUrl}
                        onChange={(e) => onRepoChange(e.target.value)}
                        className="font-mono"
                    />
                </Field>
                <Field label="Branch">
                    <Input
                        aria-label="Branch"
                        placeholder="main"
                        value={branch}
                        onChange={(e) => onBranchChange(e.target.value)}
                        className="font-mono"
                    />
                </Field>
            </div>
            <Field label="SSH key">
                <SearchSelect
                    searchable
                    aria-label="SSH key"
                    searchPlaceholder="Search SSH keys…"
                    value={sshKeyId || 'none'}
                    onValueChange={(v) => onSshKeyChange(v === 'none' ? '' : v)}
                    options={[iconOption('none', 'None (HTTPS / Public)', Globe), ...sshKeys.map(sshKeyOption)]}
                />
                <p className="flex items-center gap-1 text-[11px] text-muted-foreground">
                    <KeyRound className="size-3 shrink-0" />
                    <span>
                        Used for <span className="font-mono">git@…</span> URLs.{' '}
                        <Link href="/ssh-keys" className="underline underline-offset-2 hover:text-foreground">
                            {sshKeys.length === 0 ? 'Add an SSH key' : 'Manage SSH keys'}
                        </Link>
                    </span>
                </p>
            </Field>
        </div>
    );
}

/**
 * Git provider, repository and branch. A provider gets searchable lists; a public repository,
 * and any failed lookup, is typed by hand.
 */
export function GitSourceFields({
    providers,
    providerId,
    repoUrl,
    branch,
    onProviderChange,
    onRepoChange,
    onBranchChange,
    sshKeys,
    sshKeyId = '',
    onSshKeyChange,
}: {
    providers: GitProviderOption[];
    /** Empty for a public repository. */
    providerId: string;
    repoUrl: string;
    branch: string;
    onProviderChange: (id: string) => void;
    onRepoChange: (url: string) => void;
    onBranchChange: (branch: string) => void;
    /** Given for a plain Git URL: no provider is asked for, an SSH key is. */
    sshKeys?: SshKeyItem[];
    sshKeyId?: string;
    onSshKeyChange?: (id: string) => void;
}) {
    if (sshKeys && onSshKeyChange) {
        return (
            <CustomGitFields
                repoUrl={repoUrl}
                branch={branch}
                onRepoChange={onRepoChange}
                onBranchChange={onBranchChange}
                sshKeys={sshKeys}
                sshKeyId={sshKeyId}
                onSshKeyChange={onSshKeyChange}
            />
        );
    }

    const [manual, setManual] = useState(false);
    const provider = providers.find((p) => String(p.id) === providerId);
    const repos = useListing<Repository>(provider ? `/git-providers/${providerId}/repos` : null);
    const repo = repos.items.find(
        (r) =>
            normalizeRepo(r.clone_url) === normalizeRepo(repoUrl) ||
            normalizeRepo(sshForm(r.clone_url)) === normalizeRepo(repoUrl),
    );
    const branches = useListing<string>(
        provider && repo ? `/git-providers/${providerId}/branches?repo=${encodeURIComponent(repo.full_name)}` : null,
    );

    const pickRepo = !manual && !!provider && (repos.loading || repos.items.length > 0);
    const pickBranch = pickRepo && !!repo && (branches.loading || branches.items.length > 0);
    const error = provider && !manual ? (repos.error ?? branches.error) : null;

    const repoOptions: SearchSelectOption[] = repos.items.map((r) => ({
        ...iconOption(r.full_name, r.full_name, r.private ? Lock : BookMarked, r.private ? 'Private' : undefined),
        icon: <OwnerAvatar url={r.avatar_url} fallback={r.private ? Lock : BookMarked} />,
    }));
    if (repoUrl && !repo) repoOptions.unshift(iconOption(repoUrl, repoUrl, BookMarked, 'Current'));
    const branchNames = !branch || branches.items.includes(branch) ? branches.items : [branch, ...branches.items];

    return (
        <div className="flex flex-col gap-4">
            <Field label="Account">
                <SearchSelect
                    searchable
                    aria-label="Account"
                    searchPlaceholder="Search accounts…"
                    value={providerId || 'none'}
                    onValueChange={(v) => onProviderChange(v === 'none' ? '' : v)}
                    options={[iconOption('none', 'Public / None', Globe), ...providers.map(gitProviderOption)]}
                />
            </Field>
            <div className="grid gap-4 sm:grid-cols-[2fr_1fr]">
                <Field label="Repository">
                    {pickRepo ? (
                        <SearchSelect
                            aria-label="Repository"
                            searchPlaceholder="Search repositories…"
                            placeholder={repos.loading ? 'Loading repositories…' : 'Select a repository'}
                            value={repo?.full_name ?? repoUrl}
                            onValueChange={(name) => {
                                const picked = repos.items.find((r) => r.full_name === name);
                                if (!picked) return;
                                onRepoChange(picked.clone_url);
                                onBranchChange(picked.default_branch);
                            }}
                            searchable
                            options={repoOptions}
                        />
                    ) : (
                        <Input
                            aria-label="Repository URL"
                            placeholder="https://github.com/org/repo.git"
                            value={repoUrl}
                            onChange={(e) => onRepoChange(e.target.value)}
                            className="font-mono"
                        />
                    )}
                </Field>
                <Field label="Branch">
                    {pickBranch ? (
                        <SearchSelect
                            aria-label="Branch"
                            searchPlaceholder="Search branches…"
                            placeholder={branches.loading ? 'Loading branches…' : 'Select a branch'}
                            value={branch}
                            onValueChange={onBranchChange}
                            searchable
                            options={branchNames.map((name) => iconOption(name, name, GitBranch))}
                        />
                    ) : (
                        <Input
                            aria-label="Branch"
                            placeholder="main"
                            value={branch}
                            onChange={(e) => onBranchChange(e.target.value)}
                            className="font-mono"
                        />
                    )}
                </Field>
            </div>
            {provider && (
                <p className="text-[11px] text-muted-foreground">
                    {error && <span className="me-1 text-amber-700 dark:text-amber-400">{error}</span>}
                    <button
                        type="button"
                        onClick={() => setManual((v) => !v)}
                        className="cursor-pointer underline underline-offset-2 hover:text-foreground"
                    >
                        {manual
                            ? `Pick from ${PROVIDER_NAMES[provider.provider_type] ?? 'provider'}`
                            : 'Enter manually'}
                    </button>
                </p>
            )}
        </div>
    );
}
