import { Globe } from 'lucide-react';
import { SearchSelect } from '../ui/search-select';

const ZONES = ['UTC', ...Intl.supportedValuesOf('timeZone').filter((zone) => zone !== 'UTC')];

export function TimezoneSelect({ value, onChange }: { value: string; onChange: (value: string) => void }) {
    return (
        <SearchSelect
            searchable
            aria-label="Time zone"
            searchPlaceholder="Search time zones…"
            value={value}
            onValueChange={onChange}
            options={(ZONES.includes(value) ? ZONES : [value, ...ZONES]).map((zone) => ({
                value: zone,
                label: zone,
                icon: <Globe className="size-4 text-muted-foreground" />,
            }))}
        />
    );
}
