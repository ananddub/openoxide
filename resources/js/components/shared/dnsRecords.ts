export const RECORD_TYPES: { value: string; label: string; detail: string }[] = [
    ['A', 'IPv4 address'],
    ['AAAA', 'IPv6 address'],
    ['CNAME', 'Alias to another name'],
    ['TXT', 'Free-form text: SPF, DKIM, verification'],
    ['MX', 'Mail server for this zone'],
    ['NS', 'Name server delegation'],
    ['SRV', 'Service endpoint'],
    ['CAA', 'Certificate authority policy'],
    ['PTR', 'Reverse DNS pointer'],
].map(([value, detail]) => ({ value, label: value, detail }));

export const isEditable = (type: string) => RECORD_TYPES.some((option) => option.value === type);

export const isProxiable = (provider: string, type: string) =>
    provider === 'CLOUDFLARE' && ['A', 'AAAA', 'CNAME'].includes(type);

/** Mirrors `Kind::record_types` in the dns crate. */
export const recordTypesFor = (provider: string) =>
    provider === 'SPACESHIP'
        ? RECORD_TYPES.filter((option) => ['A', 'AAAA', 'CNAME', 'MX', 'TXT', 'NS'].includes(option.value))
        : RECORD_TYPES;

export const PLACEHOLDERS: Record<string, string> = {
    A: '203.0.113.10',
    AAAA: '2001:db8::1',
    CNAME: 'target.example.com',
    TXT: 'v=spf1 -all',
    NS: 'ns1.example.com',
    PTR: 'host.example.com',
};

export const TTL_RULES: Record<string, { min: number; max?: number; hint: string }> = {
    CLOUDFLARE: { min: 60, hint: 'Leave empty for Auto. At least 60s otherwise.' },
    ROUTE53: { min: 1, hint: 'Defaults to 300s.' },
    PORKBUN: { min: 600, hint: 'At least 600s.' },
    INFOMANIAK: { min: 60, max: 86400, hint: '60s to 86400s. Defaults to 300s.' },
    OVH: { min: 60, hint: 'Defaults to 3600s.' },
    HOSTINGER: { min: 60, hint: 'Defaults to 300s.' },
    SPACESHIP: { min: 60, hint: 'At least 60s. Defaults to 3600s.' },
};

export const formatTtl = (ttl: number) => {
    if (ttl <= 1) return 'Auto';
    if (ttl % 86400 === 0) return `${ttl / 86400}d`;
    if (ttl % 3600 === 0) return `${ttl / 3600}h`;
    if (ttl % 60 === 0) return `${ttl / 60}m`;
    return `${ttl}s`;
};

export const CONTENT_HINTS: Record<string, string> = {
    A: 'IPv4 address of the target server.',
    AAAA: 'IPv6 address of the target server.',
    CNAME: 'Target hostname to alias.',
    TXT: 'Text is stored exactly as you type it. Quote parts you want preserved.',
    NS: 'A name server hostname. Wrong NS data can delegate your zone away.',
    PTR: 'Canonical hostname for reverse DNS lookup.',
};

type Part = { label: string; placeholder: string; numeric?: boolean };

/** Values made of several space-separated parts, edited one field per part. */
export const PARTS: Record<string, Part[]> = {
    MX: [
        { label: 'Priority', placeholder: '10', numeric: true },
        { label: 'Mail server', placeholder: 'mail.example.com' },
    ],
    SRV: [
        { label: 'Priority', placeholder: '10', numeric: true },
        { label: 'Weight', placeholder: '60', numeric: true },
        { label: 'Port', placeholder: '5060', numeric: true },
        { label: 'Target', placeholder: 'sip.example.com' },
    ],
    CAA: [
        { label: 'Flag', placeholder: '0', numeric: true },
        { label: 'Tag', placeholder: 'issue' },
        { label: 'Value', placeholder: 'letsencrypt.org' },
    ],
};

/** Null when a stored value does not fit the usual shape (e.g. several lines) and is edited raw. */
export function splitParts(type: string, content: string): string[] | null {
    const fields = PARTS[type];
    if (!fields || content.includes('\n')) return null;
    if (!content.trim()) return fields.map(() => '');

    if (type === 'CAA') {
        // The first form is what `joinParts` writes, where a slot may still be empty.
        const match = /^(\d*) ([^ "]*) "(.*)"$/.exec(content) ?? /^\s*(\d+)\s+(\S+)\s+"?(.*?)"?\s*$/.exec(content);
        return match ? match.slice(1) : null;
    }

    const slots = content.split(' ');
    const pieces = slots.length === fields.length ? slots : content.trim().split(/\s+/);
    const fits = pieces.length === fields.length && fields.every((f, i) => !f.numeric || /^\d*$/.test(pieces[i]));
    return fits ? pieces : null;
}

export function joinParts(type: string, parts: string[]): string {
    if (parts.every((part) => !part)) return '';
    if (type === 'CAA') return `${parts[0]} ${parts[1]} "${parts[2]}"`;
    return parts.join(' ');
}

/** The value as it is saved: trimmed, and with a CAA value quoted. */
export function normalizeContent(type: string, content: string): string {
    const parts = splitParts(type, content);
    return parts
        ? joinParts(
              type,
              parts.map((part) => part.trim()),
          )
        : content.trim();
}

/** Client-side checks run on submit; the server repeats the TTL bounds. */
export function recordIssues(
    provider: string,
    data: { record_type: string; name: string; content: string; ttl: string },
    autoTtl: boolean,
): Partial<Record<'name' | 'content' | 'ttl', string>> {
    const issues: Partial<Record<'name' | 'content' | 'ttl', string>> = {};
    if (!data.name.trim()) issues.name = 'Record name is required (use @ for the zone itself).';
    const parts = splitParts(data.record_type, data.content);
    if (!data.content.trim()) issues.content = 'Record content is required.';
    else if (parts?.some((part) => !part.trim())) issues.content = `Fill in every ${data.record_type} field.`;

    const rule = TTL_RULES[provider];
    const ttl = data.ttl.trim();
    if (ttl && !autoTtl && rule) {
        const seconds = Number(ttl);
        if (!Number.isInteger(seconds) || seconds < 0) issues.ttl = 'TTL must be a whole number of seconds.';
        else if (seconds > 0 && seconds < rule.min)
            issues.ttl = `The minimum TTL for this provider is ${rule.min} seconds.`;
        else if (rule.max && seconds > rule.max)
            issues.ttl = `The maximum TTL for this provider is ${rule.max} seconds.`;
    }
    return issues;
}
