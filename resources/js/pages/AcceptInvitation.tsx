import { Head, router } from '@inertiajs/react';
import { useState } from 'react';
import { Button } from '../components/ui/button';
import { WorkspaceBadge } from '../components/workspace/WorkspaceBadge';
import { ROLE_LABEL, type WorkspaceRole } from '../types/workspace';

export default function AcceptInvitation({
    token,
    workspaceName,
    role,
    inviter,
}: {
    token: string;
    workspaceName: string;
    role: WorkspaceRole;
    inviter: string | null;
}) {
    const [joining, setJoining] = useState(false);

    return (
        <>
            <Head title="Join workspace" />
            <div className="mx-auto flex w-full max-w-md flex-1 flex-col items-center justify-center gap-5 py-10 text-center">
                <WorkspaceBadge name={workspaceName} id={workspaceName.length} className="size-12 rounded-xl text-xl" />
                <div className="space-y-1.5">
                    <h2 className="text-xl font-semibold tracking-[-0.02em]">Join {workspaceName}</h2>
                    <p className="text-[13px] text-muted-foreground">
                        {inviter ? `${inviter} invited you` : 'You were invited'} as {ROLE_LABEL[role].toLowerCase()}.
                    </p>
                </div>
                <div className="flex gap-2">
                    <Button variant="outline" onClick={() => router.visit('/projects')} className="h-9 px-4">
                        Not now
                    </Button>
                    <Button
                        disabled={joining}
                        onClick={() =>
                            router.post(
                                `/invitations/${token}`,
                                {},
                                {
                                    onStart: () => setJoining(true),
                                    onFinish: () => setJoining(false),
                                },
                            )
                        }
                        className="h-9 px-4"
                    >
                        {joining ? 'Joining…' : 'Join workspace'}
                    </Button>
                </div>
            </div>
        </>
    );
}
