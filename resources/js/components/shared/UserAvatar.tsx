import { User as UserIcon } from 'lucide-react';
import { useEffect, useState } from 'react';

const SIZES = {
    xs: { box: 'size-5', icon: 'size-3' },
    sm: { box: 'size-6', icon: 'size-3.5' },
    xl: { box: 'size-14', icon: 'size-6' },
} as const;

export function UserAvatar({
    avatar,
    size = 'sm',
    rounded = 'rounded-full',
}: {
    avatar?: string | null;
    size?: keyof typeof SIZES;
    rounded?: string;
}) {
    const [failed, setFailed] = useState(false);
    useEffect(() => setFailed(false), [avatar]);

    const { box, icon } = SIZES[size];
    const base = `${box} shrink-0 ${rounded}`;

    if (avatar && avatar.startsWith('#')) {
        return (
            <span className={`flex items-center justify-center text-white ${base}`} style={{ backgroundColor: avatar }}>
                <UserIcon className={icon} />
            </span>
        );
    }

    if (avatar && !failed) {
        return (
            <img
                src={avatar}
                alt=""
                referrerPolicy="no-referrer"
                onError={() => setFailed(true)}
                className={`bg-muted object-cover ${base}`}
            />
        );
    }

    return (
        <span className={`flex items-center justify-center bg-foreground/[0.06] text-muted-foreground ${base}`}>
            <UserIcon className={icon} />
        </span>
    );
}
