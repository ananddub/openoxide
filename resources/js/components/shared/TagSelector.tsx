import { type MouseEvent, useEffect, useMemo, useRef, useState } from 'react';
import { Check, ChevronDown, Plus, Search, Tags as TagsIcon, X } from 'lucide-react';
import { cn } from '../../lib/utils';
import { Button } from '../ui/button';
import { Popover, PopoverContent, PopoverTrigger } from '../ui/popover';
import { TagBadge } from './TagBadge';

export interface TagItem {
    id: number;
    name: string;
    color: string;
}

interface TagSelectorProps {
    availableTags: TagItem[];
    selectedTags: string[];
    onTagsChange: (tags: string[]) => void;
    placeholder?: string;
    disabled?: boolean;
    variant?: 'form' | 'filter';
    allowCreate?: boolean;
    className?: string;
}

export function TagSelector({
    availableTags,
    selectedTags,
    onTagsChange,
    placeholder = 'Tags',
    disabled = false,
    variant = 'form',
    allowCreate = true,
    className,
}: TagSelectorProps) {
    const [open, setOpen] = useState(false);
    const [searchQuery, setSearchQuery] = useState('');
    const inputRef = useRef<HTMLInputElement>(null);

    useEffect(() => {
        if (open) {
            setTimeout(() => inputRef.current?.focus({ preventScroll: true }), 0);
        }
    }, [open]);

    const handleToggleTag = (tagName: string) => {
        const clean = tagName.trim().toLowerCase();
        if (!clean) return;
        if (selectedTags.includes(clean)) {
            onTagsChange(selectedTags.filter((t) => t !== clean));
        } else {
            onTagsChange([...selectedTags, clean]);
        }
    };

    const handleRemoveTag = (tagName: string, e?: MouseEvent) => {
        e?.stopPropagation();
        onTagsChange(selectedTags.filter((t) => t.toLowerCase() !== tagName.toLowerCase()));
    };

    const handleClearAll = () => {
        onTagsChange([]);
    };

    const filteredTags = useMemo(() => {
        if (!searchQuery.trim()) return availableTags;
        const q = searchQuery.toLowerCase();
        return availableTags.filter((t) => t.name.toLowerCase().includes(q));
    }, [availableTags, searchQuery]);

    const selectedTagObjects = useMemo(() => {
        return selectedTags.map((st) => {
            const found = availableTags.find((t) => t.name.toLowerCase() === st.toLowerCase());
            return {
                name: found?.name ?? st,
                key: st,
                color: found?.color || '#3b82f6',
            };
        });
    }, [selectedTags, availableTags]);

    const query = searchQuery.trim();
    const hasExactMatch = availableTags.some((t) => t.name.toLowerCase() === query.toLowerCase());
    const showAddRow = allowCreate && variant === 'form' && query.length > 0 && !hasExactMatch;

    return (
        <Popover
            open={open}
            onOpenChange={(next) => {
                setOpen(next);
                if (!next) setSearchQuery('');
            }}
        >
            <PopoverTrigger
                render={
                    <Button
                        type="button"
                        variant="outline"
                        disabled={disabled}
                        className={cn(
                            'w-full cursor-pointer justify-between gap-2 border-border bg-card font-normal text-foreground shadow-[0_1px_1px_rgba(0,0,0,0.02)] hover:bg-card',
                            variant === 'filter'
                                ? 'h-8 w-auto rounded-lg border-[0.5px] px-2.5 py-0 text-[13px] font-medium tracking-[-0.01em] hover:border-foreground/25'
                                : 'h-auto min-h-9 rounded-md px-3 py-1.5 text-sm',
                            disabled && 'cursor-not-allowed opacity-50',
                            className,
                        )}
                    >
                        {variant === 'filter' ? (
                            <div className="flex min-w-0 flex-1 items-center gap-2">
                                <TagsIcon className="size-3.5 shrink-0 text-muted-foreground" />
                                <span className={cn(selectedTags.length > 0 && 'font-medium text-foreground')}>
                                    {placeholder}
                                    {selectedTags.length > 0 ? ` (${selectedTags.length})` : ''}
                                </span>
                            </div>
                        ) : (
                            <div className="flex min-w-0 flex-1 flex-wrap items-center gap-1.5">
                                {selectedTagObjects.length > 0 ? (
                                    selectedTagObjects.map((t) => (
                                        <TagBadge
                                            key={t.key}
                                            name={t.name}
                                            color={t.color}
                                            className="px-1.5 py-0 text-[11px] font-medium"
                                        >
                                            <span
                                                role="button"
                                                tabIndex={0}
                                                onClick={(e) => handleRemoveTag(t.key, e)}
                                                onKeyDown={(e) => {
                                                    if (e.key === 'Enter' || e.key === ' ') {
                                                        e.preventDefault();
                                                        handleRemoveTag(t.key);
                                                    }
                                                }}
                                                className="ml-0.5 cursor-pointer rounded-full text-muted-foreground hover:text-foreground"
                                            >
                                                <X className="size-3" />
                                            </span>
                                        </TagBadge>
                                    ))
                                ) : (
                                    <span className="flex items-center gap-1.5 text-sm font-normal text-muted-foreground">
                                        <TagsIcon className="size-3.5" />
                                        {placeholder}
                                    </span>
                                )}
                            </div>
                        )}
                        <ChevronDown
                            className={cn(
                                'size-4 shrink-0 text-muted-foreground opacity-70 transition-transform duration-150',
                                open && 'rotate-180',
                            )}
                        />
                    </Button>
                }
            />

            <PopoverContent align={variant === 'filter' ? 'end' : 'start'} className="bg-popover p-0 text-foreground">
                <div className="flex flex-col">
                    <div className="sticky top-0 z-10 flex items-center gap-2 border-b border-border/60 bg-popover px-3">
                        <Search className="size-4 shrink-0 text-muted-foreground/70" />
                        <input
                            ref={inputRef}
                            type="text"
                            placeholder="Search tags..."
                            value={searchQuery}
                            onChange={(e) => setSearchQuery(e.target.value)}
                            className="h-10 min-w-0 flex-1 bg-transparent text-[13px] text-foreground outline-none placeholder:text-muted-foreground/70"
                        />
                        {selectedTags.length > 0 && (
                            <button
                                type="button"
                                onClick={handleClearAll}
                                className="h-6 shrink-0 cursor-pointer rounded-md px-1.5 text-xs font-medium text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
                            >
                                Clear
                            </button>
                        )}
                    </div>

                    <div className="flex max-h-56 flex-col gap-px overflow-y-auto p-1">
                        {filteredTags.length > 0 ? (
                            filteredTags.map((tag) => {
                                const isSelected = selectedTags.includes(tag.name.toLowerCase());
                                return (
                                    <button
                                        key={tag.id}
                                        type="button"
                                        onClick={() => handleToggleTag(tag.name)}
                                        className={cn(
                                            'flex w-full cursor-pointer items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-[13px] transition-colors outline-none hover:bg-accent/70 focus-visible:bg-accent/70',
                                            isSelected && 'font-medium',
                                        )}
                                    >
                                        <span className="flex min-w-0 items-center gap-2">
                                            <span
                                                className="size-2 shrink-0 rounded-full ring-1 ring-black/10 ring-inset dark:ring-white/15"
                                                style={{
                                                    backgroundColor: tag.color || '#3b82f6',
                                                }}
                                            />
                                            <span className="truncate text-foreground">{tag.name}</span>
                                        </span>
                                        {isSelected && <Check className="size-4 shrink-0 text-foreground" />}
                                    </button>
                                );
                            })
                        ) : !showAddRow ? (
                            <div className="px-2 py-6 text-center text-[13px] text-muted-foreground">
                                {availableTags.length === 0
                                    ? allowCreate && variant === 'form'
                                        ? 'No tags yet — create some in Tags or type to add.'
                                        : 'No tags yet — create some in Tags.'
                                    : 'No tags match your search.'}
                            </div>
                        ) : null}
                    </div>

                    {showAddRow && (
                        <button
                            type="button"
                            onClick={() => {
                                handleToggleTag(query);
                                setSearchQuery('');
                            }}
                            className="flex w-full cursor-pointer items-center gap-2 border-t border-border/60 px-3 py-2 text-left text-[13px] font-medium text-foreground transition-colors outline-none hover:bg-accent/70 focus-visible:bg-accent/70"
                        >
                            <Plus className="size-3.5 shrink-0 text-muted-foreground" />
                            <span className="truncate">Add &ldquo;{query}&rdquo; as a new tag</span>
                        </button>
                    )}
                </div>
            </PopoverContent>
        </Popover>
    );
}
