import { router, useForm, usePage } from '@inertiajs/react';
import { Camera, Check, Copy, Loader2, Lock, LogOut, Mail, MailCheck, Search, Trash2, UserPlus, X } from 'lucide-react';
import { type ChangeEvent, type FormEvent, type ReactNode, useEffect, useId, useRef, useState } from 'react';
import { copyText } from '../../lib/clipboard';
import { fullDate } from '../../lib/deployment-format';
import { toast } from '../../lib/toast';
import {
    canManageWorkspace,
    type SharedWorkspaces,
    type WorkspaceInvitationView,
    type WorkspaceMemberView,
    type WorkspaceRole,
    type WorkspaceSettingsData,
} from '../../types/workspace';
import { ConfirmDialog } from '../ListKit';
import { Button } from '../ui/button';
import { Input } from '../ui/input';
import { SearchSelect } from '../ui/search-select';
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '../ui/sheet';
import { WorkspaceBadge, WorkspaceRoleBadge } from './WorkspaceBadge';

const PHOTO_TYPES = ['image/png', 'image/jpeg', 'image/gif', 'image/webp', 'image/bmp'];
const PHOTO_MAX_BYTES = 2 * 1024 * 1024;

const ROLE_OPTIONS = [
    {
        value: 'member',
        label: 'Member',
        detail: 'Uses the workspace’s servers, projects and providers.',
    },
    {
        value: 'admin',
        label: 'Admin',
        detail: 'Also manages members, photo and settings.',
    },
];

const inviteLink = (token: string) => `${window.location.origin}/invitations/${token}`;
const refresh = () => router.reload({ only: ['workspaceSettings'] });

type SharedProps = {
    auth: { user: { id: number }; workspaces: SharedWorkspaces };
};

function Section({
    title,
    description,
    action,
    tone = 'default',
    children,
}: {
    title: string;
    description?: string;
    action?: ReactNode;
    tone?: 'default' | 'danger';
    children: ReactNode;
}) {
    return (
        <section className="flex flex-col gap-4 border-b border-border py-6 first:pt-0 last:border-b-0 last:pb-0">
            <header className="flex items-start justify-between gap-4">
                <div className="min-w-0">
                    <h3 className={`text-[13px] font-semibold ${tone === 'danger' ? 'text-destructive' : ''}`}>
                        {title}
                    </h3>
                    {description && <p className="mt-1 text-xs leading-relaxed text-muted-foreground">{description}</p>}
                </div>
                {action}
            </header>
            {children}
        </section>
    );
}

function Identity({ canManage }: { canManage: boolean }) {
    const { active } = usePage<SharedProps>().props.auth.workspaces;
    const nameId = useId();
    const fileRef = useRef<HTMLInputElement>(null);
    const [uploading, setUploading] = useState(false);
    const { data, setData, patch, processing, errors } = useForm({
        name: active.name,
    });
    const unchanged = data.name.trim() === active.name;

    const saveName = (event: FormEvent) => {
        event.preventDefault();
        if (processing || !data.name.trim() || unchanged) return;
        patch(`/workspaces/${active.id}`, {
            preserveScroll: true,
            onSuccess: refresh,
        });
    };

    const upload = (event: ChangeEvent<HTMLInputElement>) => {
        const photo = event.target.files?.[0];
        event.target.value = '';
        if (!photo) return;
        if (!PHOTO_TYPES.includes(photo.type)) return void toast.error('Choose a PNG, JPEG, GIF, WebP or BMP image.');
        if (photo.size > PHOTO_MAX_BYTES) return void toast.error('The photo must be 2 MB or smaller.');
        router.post(
            `/workspaces/${active.id}/photo`,
            { photo },
            {
                forceFormData: true,
                preserveScroll: true,
                onSuccess: refresh,
                onStart: () => setUploading(true),
                onFinish: () => setUploading(false),
                onError: (messages) => toast.error(Object.values(messages)[0]),
            },
        );
    };

    const remove = () =>
        router.delete(`/workspaces/${active.id}/photo`, {
            preserveScroll: true,
            onSuccess: refresh,
            onStart: () => setUploading(true),
            onFinish: () => setUploading(false),
        });

    const dirty = canManage && !unchanged;
    const photoHint = 'PNG, JPEG, GIF, WebP or BMP · up to 2 MB';

    return (
        <Section
            title="Workspace profile"
            description="How this workspace appears in the switcher for everyone who belongs to it."
        >
            <form onSubmit={saveName} className="overflow-hidden rounded-xl border border-border bg-foreground/[0.015]">
                <div className="flex items-start gap-6 p-5">
                    <div className="flex shrink-0 flex-col items-center gap-2">
                        {canManage ? (
                            <button
                                type="button"
                                disabled={uploading}
                                onClick={() => fileRef.current?.click()}
                                aria-label={active.photo_url ? 'Change workspace photo' : 'Upload workspace photo'}
                                className="group relative cursor-pointer rounded-2xl outline-none focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-offset-2 focus-visible:ring-offset-popover disabled:cursor-wait"
                            >
                                <WorkspaceBadge
                                    name={active.name}
                                    id={active.id}
                                    photoUrl={active.photo_url}
                                    className={`size-[88px] rounded-2xl text-4xl ring-1 ring-foreground/10 transition-opacity ${uploading ? 'opacity-40' : ''}`}
                                />
                                <span className="absolute inset-0 flex flex-col items-center justify-center gap-1 rounded-2xl bg-black/55 text-[11px] font-medium text-white opacity-0 backdrop-blur-[1px] transition-opacity group-hover:opacity-100 group-focus-visible:opacity-100">
                                    {uploading ? (
                                        <Loader2 className="size-5 animate-spin" />
                                    ) : (
                                        <Camera className="size-5" />
                                    )}
                                    {uploading ? 'Uploading' : active.photo_url ? 'Change' : 'Upload'}
                                </span>
                            </button>
                        ) : (
                            <WorkspaceBadge
                                name={active.name}
                                id={active.id}
                                photoUrl={active.photo_url}
                                className="size-[88px] rounded-2xl text-4xl ring-1 ring-foreground/10"
                            />
                        )}
                        {canManage && active.photo_url && (
                            <button
                                type="button"
                                disabled={uploading}
                                onClick={remove}
                                className="cursor-pointer rounded text-xs text-muted-foreground transition-colors outline-none hover:text-destructive focus-visible:ring-2 focus-visible:ring-ring/40 disabled:opacity-50"
                            >
                                Remove photo
                            </button>
                        )}
                    </div>

                    <div className="flex min-w-0 flex-1 flex-col gap-1.5">
                        <label htmlFor={nameId} className="text-xs font-medium">
                            Workspace name
                        </label>
                        <div className="relative">
                            <Input
                                id={nameId}
                                value={data.name}
                                onChange={(event) => setData('name', event.target.value)}
                                disabled={!canManage}
                                maxLength={80}
                                aria-invalid={!!errors.name}
                                className={`h-10 text-[13px] ${canManage ? '' : 'pr-9'}`}
                            />
                            {!canManage && (
                                <Lock className="pointer-events-none absolute top-1/2 right-3 size-3.5 -translate-y-1/2 text-muted-foreground" />
                            )}
                        </div>
                        {errors.name ? (
                            <p className="text-xs text-destructive">{errors.name}</p>
                        ) : (
                            <p className="text-xs leading-relaxed text-muted-foreground">
                                {canManage
                                    ? `Click the photo to replace it. ${photoHint}.`
                                    : 'Only an owner or admin can edit the photo and name.'}
                            </p>
                        )}
                    </div>
                </div>

                {canManage && (
                    <div className="flex h-12 items-center justify-between gap-3 border-t border-border bg-foreground/[0.03] px-5">
                        <p className="flex items-center gap-2 text-xs text-muted-foreground">
                            {dirty && <span className="size-1.5 rounded-full bg-amber-500" aria-hidden="true" />}
                            {dirty ? 'You have unsaved changes.' : 'Changes apply to everyone immediately.'}
                        </p>
                        <div className="flex items-center gap-2">
                            {dirty && (
                                <Button
                                    type="button"
                                    variant="ghost"
                                    size="sm"
                                    disabled={processing}
                                    onClick={() => setData('name', active.name)}
                                >
                                    Reset
                                </Button>
                            )}
                            <Button type="submit" size="sm" disabled={processing || !data.name.trim() || unchanged}>
                                {processing ? 'Saving…' : 'Save changes'}
                            </Button>
                        </div>
                    </div>
                )}
                <input
                    ref={fileRef}
                    type="file"
                    accept={PHOTO_TYPES.join(',')}
                    onChange={upload}
                    className="hidden"
                    aria-label="Workspace photo"
                />
            </form>
        </Section>
    );
}

function InviteForm({ canGrantAdmin }: { canGrantAdmin: boolean }) {
    const emailId = useId();
    const { data, setData, post, processing, reset, errors } = useForm({ email: '', role: 'member' });
    const roles = canGrantAdmin ? ROLE_OPTIONS : ROLE_OPTIONS.slice(0, 1);

    const submit = (event: FormEvent) => {
        event.preventDefault();
        if (processing || !data.email.trim()) return;
        post('/workspace-invitations', {
            preserveScroll: true,
            onSuccess: () => {
                reset();
                refresh();
            },
            onError: (messages) => toast.error(Object.values(messages)[0]),
        });
    };

    return (
        <form onSubmit={submit} className="flex flex-col gap-2 border-b border-border bg-foreground/[0.015] p-4">
            <label htmlFor={emailId} className="text-xs font-medium">
                Invite a teammate
            </label>
            <div className="flex items-center gap-2">
                <Input
                    id={emailId}
                    type="email"
                    value={data.email}
                    onChange={(event) => setData('email', event.target.value)}
                    placeholder="teammate@example.com"
                    aria-invalid={!!errors.email}
                    className="h-9 flex-1 text-[13px]"
                />
                <SearchSelect
                    aria-label="Invitation role"
                    options={roles}
                    value={data.role}
                    onValueChange={(role) => setData('role', role)}
                    disabled={roles.length === 1}
                    className="w-32 shrink-0"
                />
                <Button type="submit" disabled={processing || !data.email.trim()} className="h-9 shrink-0 gap-1.5">
                    <UserPlus className="size-3.5" />
                    {processing ? 'Inviting…' : 'Invite'}
                </Button>
            </div>
            {errors.email ? (
                <p className="text-xs text-destructive">{errors.email}</p>
            ) : (
                <p className="text-xs text-muted-foreground">
                    Creates a link that works only for this email address and expires in 7 days.
                </p>
            )}
        </form>
    );
}

function MemberAvatar({ member }: { member: WorkspaceMemberView }) {
    return (
        <span
            aria-hidden="true"
            className="flex size-9 shrink-0 items-center justify-center rounded-full text-xs font-semibold text-white ring-1 ring-foreground/10"
            style={{ backgroundColor: `hsl(${(member.user_id * 67) % 360} 45% 42%)` }}
        >
            {member.name.charAt(0).toUpperCase()}
        </span>
    );
}

function MemberRow({
    member,
    isSelf,
    canChangeRole,
    canRemove,
    onRemove,
}: {
    member: WorkspaceMemberView;
    isSelf: boolean;
    canChangeRole: boolean;
    canRemove: boolean;
    onRemove: () => void;
}) {
    const changeRole = (role: string) =>
        router.patch(`/workspace-members/${member.id}`, { role }, { preserveScroll: true, onSuccess: refresh });

    return (
        <li className="flex items-center gap-3 px-4 py-3 transition-colors hover:bg-foreground/[0.02]">
            <MemberAvatar member={member} />
            <div className="min-w-0 flex-1">
                <p className="flex items-center gap-2 text-[13px] font-medium">
                    <span className="truncate">{member.name}</span>
                    {isSelf && (
                        <span className="rounded-full bg-foreground/[0.06] px-1.5 py-px text-[10px] font-medium text-muted-foreground">
                            You
                        </span>
                    )}
                </p>
                <p className="truncate text-xs text-muted-foreground">{member.email}</p>
            </div>
            {canChangeRole ? (
                <SearchSelect
                    variant="toolbar"
                    aria-label={`${member.name} role`}
                    options={ROLE_OPTIONS}
                    value={member.role}
                    onValueChange={changeRole}
                />
            ) : (
                <WorkspaceRoleBadge role={member.role} />
            )}
            <span className="flex size-7 shrink-0 items-center justify-center">
                {canRemove && (
                    <button
                        type="button"
                        aria-label={`Remove ${member.name}`}
                        title="Remove member"
                        onClick={onRemove}
                        className="flex size-7 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors outline-none hover:bg-destructive/10 hover:text-destructive focus-visible:ring-2 focus-visible:ring-ring/40"
                    >
                        <Trash2 className="size-3.5" />
                    </button>
                )}
            </span>
        </li>
    );
}

const SEARCH_THRESHOLD = 6;

function Members({
    members,
    manager,
    owner,
    selfId,
    onRemove,
}: {
    members: WorkspaceMemberView[];
    manager: boolean;
    owner: boolean;
    selfId: number;
    onRemove: (member: WorkspaceMemberView) => void;
}) {
    const [query, setQuery] = useState('');
    const searchable = members.length >= SEARCH_THRESHOLD;
    const needle = query.trim().toLowerCase();
    const visible = needle
        ? members.filter((m) => m.name.toLowerCase().includes(needle) || m.email.toLowerCase().includes(needle))
        : members;
    const canActOn = (member: WorkspaceMemberView) =>
        manager && member.role !== 'owner' && member.user_id !== selfId && (owner || member.role === 'member');

    return (
        <Section
            title="Members"
            description={
                manager
                    ? 'Invite people to this workspace and choose what they can do.'
                    : 'People who have access to this workspace. Only an owner or admin can change this.'
            }
        >
            <div className="overflow-hidden rounded-xl border border-border">
                {manager && <InviteForm canGrantAdmin={owner} />}
                <div className="flex h-11 items-center justify-between gap-3 border-b border-border px-4">
                    <p className="text-xs font-medium text-muted-foreground">
                        {members.length} {members.length === 1 ? 'person' : 'people'}
                    </p>
                    {searchable && (
                        <div className="relative w-56">
                            <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
                            <Input
                                value={query}
                                onChange={(event) => setQuery(event.target.value)}
                                placeholder="Search members"
                                aria-label="Search members"
                                className="h-7 pl-8 text-xs"
                            />
                        </div>
                    )}
                </div>
                {visible.length === 0 ? (
                    <p className="px-4 py-8 text-center text-xs text-muted-foreground">No members match “{query}”.</p>
                ) : (
                    <ul className="divide-y divide-border">
                        {visible.map((member) => (
                            <MemberRow
                                key={member.id}
                                member={member}
                                isSelf={member.user_id === selfId}
                                canChangeRole={owner && canActOn(member)}
                                canRemove={canActOn(member)}
                                onRemove={() => onRemove(member)}
                            />
                        ))}
                    </ul>
                )}
                {manager && members.length === 1 && (
                    <p className="border-t border-border bg-foreground/[0.015] px-4 py-3 text-xs text-muted-foreground">
                        You’re the only one here. Invite a teammate above to share servers and projects.
                    </p>
                )}
            </div>
        </Section>
    );
}

function expiryLabel(raw: string) {
    const ms = new Date(raw).getTime() - Date.now();
    if (Number.isNaN(ms)) return undefined;
    if (ms <= 0) return 'Expired';
    const days = Math.floor(ms / 86_400_000);
    if (days >= 1) return `Expires in ${days} ${days === 1 ? 'day' : 'days'}`;
    return 'Expires today';
}

function InvitationRow({ invitation }: { invitation: WorkspaceInvitationView }) {
    const [copied, setCopied] = useState(false);
    const timer = useRef<number>(undefined);
    useEffect(() => () => window.clearTimeout(timer.current), []);
    const expiry = expiryLabel(invitation.expires_at);

    const copy = async () => {
        if (!(await copyText(inviteLink(invitation.token)))) return void toast.error('Could not copy the link.');
        toast.success('Invitation link copied.');
        setCopied(true);
        window.clearTimeout(timer.current);
        timer.current = window.setTimeout(() => setCopied(false), 2000);
    };

    return (
        <li className="flex items-center gap-3 px-4 py-3 transition-colors hover:bg-foreground/[0.02]">
            <span className="flex size-9 shrink-0 items-center justify-center rounded-full border border-dashed border-border bg-foreground/[0.03] text-muted-foreground">
                <Mail className="size-4" />
            </span>
            <div className="min-w-0 flex-1">
                <p className="truncate text-[13px] font-medium">{invitation.email}</p>
                <p
                    className={`text-xs ${expiry === 'Expired' ? 'text-destructive' : 'text-muted-foreground'}`}
                    title={fullDate(invitation.expires_at)}
                >
                    {expiry ?? `Expires ${fullDate(invitation.expires_at)}`}
                </p>
            </div>
            <WorkspaceRoleBadge role={invitation.role} />
            <Button variant="outline" size="sm" onClick={copy} className="w-28">
                {copied ? <Check className="text-emerald-500" /> : <Copy />}
                {copied ? 'Copied' : 'Copy link'}
            </Button>
            <button
                type="button"
                aria-label={`Revoke invitation for ${invitation.email}`}
                title="Revoke invitation"
                onClick={() =>
                    router.delete(`/workspace-invitations/${invitation.id}`, {
                        preserveScroll: true,
                        onSuccess: refresh,
                    })
                }
                className="flex size-7 shrink-0 cursor-pointer items-center justify-center rounded-md text-muted-foreground transition-colors outline-none hover:bg-destructive/10 hover:text-destructive focus-visible:ring-2 focus-visible:ring-ring/40"
            >
                <X className="size-4" />
            </button>
        </li>
    );
}

function Invitations({ invitations }: { invitations: WorkspaceInvitationView[] }) {
    return (
        <Section
            title="Pending invitations"
            description="Share the link with the person; it only works for their email address."
        >
            <div className="overflow-hidden rounded-xl border border-border">
                <div className="flex h-11 items-center border-b border-border px-4">
                    <p className="text-xs font-medium text-muted-foreground">{invitations.length} pending</p>
                </div>
                {invitations.length === 0 ? (
                    <div className="flex flex-col items-center gap-2 px-4 py-8 text-center">
                        <span className="flex size-9 items-center justify-center rounded-full bg-foreground/[0.05] text-muted-foreground">
                            <MailCheck className="size-4" />
                        </span>
                        <p className="text-xs text-muted-foreground">
                            No pending invitations. Invites you send appear here until they’re accepted.
                        </p>
                    </div>
                ) : (
                    <ul className="divide-y divide-border">
                        {invitations.map((invitation) => (
                            <InvitationRow key={invitation.id} invitation={invitation} />
                        ))}
                    </ul>
                )}
            </div>
        </Section>
    );
}

function Skeleton() {
    return (
        <div className="flex animate-pulse flex-col gap-4" aria-busy="true">
            <div className="h-24 rounded-xl bg-foreground/[0.05]" />
            <div className="h-10 rounded-lg bg-foreground/[0.05]" />
            <div className="h-40 rounded-xl bg-foreground/[0.05]" />
        </div>
    );
}

/** Photo, name, members, invitations and the danger zone of the active workspace. */
export function WorkspaceSettingsPanel({ settings }: { settings?: WorkspaceSettingsData }) {
    const { auth } = usePage<SharedProps>().props;
    const { active } = auth.workspaces;
    const manager = canManageWorkspace(active.role);
    const owner = active.role === 'owner';
    const [removing, setRemoving] = useState<WorkspaceMemberView | null>(null);
    const [deleting, setDeleting] = useState(false);
    const [leaving, setLeaving] = useState(false);

    if (!settings) return <Skeleton />;
    const { members, invitations } = settings;
    const self = members.find((member) => member.user_id === auth.user.id);

    return (
        <div key={active.id}>
            <Identity canManage={manager} />

            <Members members={members} manager={manager} owner={owner} selfId={auth.user.id} onRemove={setRemoving} />

            {manager && <Invitations invitations={invitations} />}

            {(!owner || !active.is_personal) && (
                <Section
                    tone="danger"
                    title="Danger zone"
                    description={
                        owner ? 'Irreversible actions for this workspace.' : 'Actions that affect your own access.'
                    }
                >
                    <div className="flex items-center justify-between gap-6 rounded-xl border border-destructive/30 bg-destructive/[0.03] p-4">
                        <div className="min-w-0">
                            <p className="text-[13px] font-medium">
                                {owner ? 'Delete this workspace' : 'Leave this workspace'}
                            </p>
                            <p className="mt-0.5 text-xs leading-relaxed text-muted-foreground">
                                {owner
                                    ? 'Permanently removes the workspace and its memberships. It must hold no servers or projects first.'
                                    : 'You will lose access to this workspace’s servers and projects. An owner or admin can invite you back.'}
                            </p>
                        </div>
                        {owner ? (
                            <Button
                                variant="destructive"
                                size="sm"
                                className="shrink-0"
                                onClick={() => setDeleting(true)}
                            >
                                <Trash2 /> Delete workspace
                            </Button>
                        ) : (
                            <Button
                                variant="destructive"
                                size="sm"
                                className="shrink-0"
                                onClick={() => setLeaving(true)}
                            >
                                <LogOut /> Leave workspace
                            </Button>
                        )}
                    </div>
                </Section>
            )}

            <ConfirmDialog
                open={leaving}
                onClose={() => setLeaving(false)}
                onConfirm={() => {
                    if (self) router.delete(`/workspace-members/${self.id}`, { onFinish: () => setLeaving(false) });
                }}
                title="Leave workspace"
                description={`You will lose access to "${active.name}" and everything in it.`}
                confirmLabel="Leave"
            />
            <ConfirmDialog
                open={!!removing}
                onClose={() => setRemoving(null)}
                onConfirm={() => {
                    if (removing)
                        router.delete(`/workspace-members/${removing.id}`, {
                            preserveScroll: true,
                            onSuccess: refresh,
                            onFinish: () => setRemoving(null),
                        });
                }}
                title="Remove member"
                description={`${removing?.name} will lose access to this workspace.`}
                confirmLabel="Remove"
            />
            <ConfirmDialog
                open={deleting}
                onClose={() => setDeleting(false)}
                onConfirm={() =>
                    router.delete(`/workspaces/${active.id}`, {
                        onFinish: () => setDeleting(false),
                    })
                }
                title="Delete workspace"
                description={`This permanently removes "${active.name}" and its memberships. This can’t be undone.`}
                typeToConfirm={active.name}
            />
        </div>
    );
}

/** Opened from the workspace switcher; loads the members and invitations when it first opens. */
export function WorkspaceSettingsSheet({
    open,
    onOpenChange,
}: {
    open: boolean;
    onOpenChange: (open: boolean) => void;
}) {
    const props = usePage<SharedProps & { workspaceSettings?: WorkspaceSettingsData }>().props;
    const { active } = props.auth.workspaces;
    const role: WorkspaceRole = active.role;
    // A redirect after a change returns the page without the on-demand props, so keep the last ones until they reload.
    const [loaded, setLoaded] = useState<WorkspaceSettingsData>();
    useEffect(() => {
        if (props.workspaceSettings) setLoaded(props.workspaceSettings);
    }, [props.workspaceSettings]);

    useEffect(() => {
        if (open) refresh();
    }, [open, active.id]);

    return (
        <Sheet open={open} onOpenChange={onOpenChange}>
            <SheetContent className="p-0 sm:data-[side=right]:w-[760px] sm:data-[side=right]:max-w-[calc(100vw-1.5rem)]">
                <SheetHeader className="gap-1.5 px-8 pt-6 pb-5 pr-16">
                    <SheetTitle className="flex items-center gap-2.5 text-base font-semibold tracking-tight">
                        Workspace settings
                        <WorkspaceRoleBadge role={role} />
                    </SheetTitle>
                    <SheetDescription className="truncate">
                        Profile, people and access for{' '}
                        <span className="font-medium text-foreground">{active.name}</span>.
                    </SheetDescription>
                </SheetHeader>
                <div className="min-h-0 flex-1 overflow-y-auto px-8 py-7">
                    <WorkspaceSettingsPanel settings={props.workspaceSettings ?? loaded} />
                </div>
            </SheetContent>
        </Sheet>
    );
}
