import { Server as ServerIcon } from 'lucide-react';
import {
    AlmaIcon,
    AlpineIcon,
    AppleIcon,
    ArchIcon,
    CentosIcon,
    DebianIcon,
    FedoraIcon,
    LinuxIcon,
    RedhatIcon,
    RockyIcon,
    UbuntuIcon,
} from './icons/BrandLogos';

// Order matters: the generic "linux" must come after every distribution.
const SYSTEMS = [
    { match: ['ubuntu'], Icon: UbuntuIcon },
    { match: ['debian'], Icon: DebianIcon },
    { match: ['alpine'], Icon: AlpineIcon },
    { match: ['fedora'], Icon: FedoraIcon },
    { match: ['rocky'], Icon: RockyIcon },
    { match: ['alma'], Icon: AlmaIcon },
    { match: ['centos'], Icon: CentosIcon },
    { match: ['red hat', 'rhel'], Icon: RedhatIcon },
    { match: ['arch linux'], Icon: ArchIcon },
    { match: ['darwin', 'macos'], Icon: AppleIcon },
    { match: ['arch'], Icon: ArchIcon },
    { match: ['linux'], Icon: LinuxIcon },
];

function systemIcon(osInfo?: string | null) {
    const info = (osInfo ?? '').toLowerCase();
    return SYSTEMS.find((system) => system.match.some((name) => info.includes(name)))?.Icon;
}

/** Bare icon for server pickers: detected OS logo, else a generic server. */
export function ServerOptionIcon({ server }: { server: { os_info?: string | null } }) {
    const Icon = systemIcon(server.os_info);
    if (Icon) return <Icon className="size-4 shrink-0" />;
    return <ServerIcon className="size-4 shrink-0 text-muted-foreground" />;
}

export function OsLogo({ osInfo, title }: { osInfo?: string | null; title?: string }) {
    const Icon = systemIcon(osInfo);

    return (
        <div
            className="flex size-8 shrink-0 items-center justify-center rounded-md border bg-muted/40 text-muted-foreground"
            title={title || osInfo || 'Server'}
        >
            {Icon ? <Icon className="size-5" /> : <ServerIcon className="size-4" />}
        </div>
    );
}
