import { Check, Copy } from 'lucide-react';
import { useState } from 'react';
import { copyText } from '../../lib/clipboard';

export const authorizeKeyCommand = (publicKey: string) =>
    `mkdir -p ~/.ssh && chmod 700 ~/.ssh && echo "${publicKey.trim()}" >> ~/.ssh/authorized_keys && chmod 600 ~/.ssh/authorized_keys`;

export const loginCommand = (username: string, host: string, port: number) =>
    `ssh ${port === 22 ? '' : `-p ${port} `}${username}@${host}`;

/** A copyable command block. */
export function CopyCommand({ command, compact }: { command: string; compact?: boolean }) {
    const [copied, setCopied] = useState(false);

    const copy = async () => {
        if (!(await copyText(command))) return;
        setCopied(true);
        window.setTimeout(() => setCopied(false), 1500);
    };

    return (
        <div className="relative rounded-lg border border-border bg-secondary/40">
            <pre
                className={`overflow-auto p-3 pr-10 font-mono text-[11px]/5 break-all whitespace-pre-wrap text-foreground ${compact ? '' : 'max-h-32'}`}
            >
                {command}
            </pre>
            <button
                type="button"
                onClick={copy}
                aria-label="Copy command"
                className="absolute top-2 right-2 flex size-7 items-center justify-center rounded-md text-muted-foreground transition-colors hover:bg-muted hover:text-foreground"
            >
                {copied ? <Check className="size-3.5" /> : <Copy className="size-3.5" />}
            </button>
        </div>
    );
}

/** Copyable one-liner that authorizes the panel's public key on a fresh VPS. */
export function SshKeyInstall({ publicKey }: { publicKey: string }) {
    return <CopyCommand command={authorizeKeyCommand(publicKey)} />;
}

/** The manual SSH key process, step by step: log in, authorize the key, wait for the connection. */
export function SshKeySteps({
    username,
    host,
    port,
    keyName,
    publicKey,
}: {
    username: string;
    host: string;
    port: number;
    keyName?: string;
    publicKey: string;
}) {
    return (
        <ol className="flex flex-col gap-4 text-xs text-muted-foreground">
            <li>
                <p className="mb-1.5 font-medium text-foreground">1. Log in to your server</p>
                <CopyCommand compact command={loginCommand(username, host, port)} />
            </li>
            <li>
                <p className="mb-1.5 font-medium text-foreground">
                    2. Run this to authorize the panel&apos;s public key
                    {keyName ? ` (${keyName})` : ''}
                </p>
                <SshKeyInstall publicKey={publicKey} />
            </li>
            <li>
                <p className="font-medium text-foreground">3. You&apos;re done</p>
                <p className="mt-0.5">The connection is tested automatically, then you can set the server up.</p>
            </li>
        </ol>
    );
}
