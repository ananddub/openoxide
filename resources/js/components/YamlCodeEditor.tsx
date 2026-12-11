import { diagnosticCount } from '@codemirror/lint';
import { Prec } from '@codemirror/state';
import { keymap, type ViewUpdate } from '@codemirror/view';
import CodeMirror from '@uiw/react-codemirror';
import { CircleCheck, CircleX } from 'lucide-react';
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { type CodeLanguage, codeExtensions, yamlLint } from '../lib/codemirror';
import { cn } from '../lib/utils';

export type { CodeLanguage };

interface YamlCodeEditorProps {
    value: string;
    onChange?: (value: string) => void;
    onSave?: () => void;
    readOnly?: boolean;
    placeholder?: string;
    language?: CodeLanguage;
    lint?: boolean;
    className?: string;
    /** Shows the IDE status bar, with this content on its left. */
    status?: ReactNode;
}

/** Undo history lives as long as the instance, so give it a `key` per document. */
export function YamlCodeEditor({
    value,
    onChange,
    onSave,
    readOnly = false,
    placeholder,
    language = 'yaml',
    lint = true,
    className,
    status,
}: YamlCodeEditorProps) {
    const hasStatusBar = status !== undefined;
    const linting = lint && language === 'yaml' && (!readOnly || hasStatusBar);
    const [cursor, setCursor] = useState({
        line: 1,
        column: 1,
        selected: 0,
        errors: 0,
    });
    const trackCursor = useCallback(({ state }: ViewUpdate) => {
        const { head, from, to } = state.selection.main;
        const line = state.doc.lineAt(head);
        const next = {
            line: line.number,
            column: head - line.from + 1,
            selected: to - from,
            errors: diagnosticCount(state),
        };
        setCursor((previous) =>
            previous.line === next.line &&
            previous.column === next.column &&
            previous.selected === next.selected &&
            previous.errors === next.errors
                ? previous
                : next,
        );
    }, []);

    const save = useRef(onSave);
    useEffect(() => {
        save.current = onSave;
    }, [onSave]);

    const extensions = useMemo(
        () => [
            ...codeExtensions(language),
            linting ? yamlLint : [],
            Prec.high(
                keymap.of([
                    {
                        key: 'Mod-s',
                        preventDefault: true,
                        run: () => {
                            save.current?.();
                            return true;
                        },
                    },
                ]),
            ),
        ],
        [language, linting],
    );

    return (
        <div
            className={cn('flex h-full min-h-[450px] w-full flex-col overflow-hidden text-left', 'bg-card', className)}
        >
            <div className="relative min-h-0 flex-1">
                <CodeMirror
                    value={value}
                    onChange={onChange}
                    onUpdate={hasStatusBar ? trackCursor : undefined}
                    readOnly={readOnly}
                    placeholder={placeholder}
                    extensions={extensions}
                    theme="none"
                    height="100%"
                    className="absolute inset-0"
                />
            </div>
            {hasStatusBar && (
                <div
                    className={cn(
                        'flex shrink-0 flex-wrap items-center justify-between gap-x-4 font-sans text-[11px]',
                        'min-h-[24px] border-t border-border/60 bg-muted/30 px-3 leading-[24px] text-muted-foreground',
                    )}
                >
                    <div className="flex items-center gap-3">
                        {status}
                        {linting ? (
                            <span className="flex items-center gap-1" title="YAML problems">
                                {cursor.errors ? <CircleX className="size-3" /> : <CircleCheck className="size-3" />}
                                {cursor.errors} {cursor.errors === 1 ? 'error' : 'errors'}
                            </span>
                        ) : (
                            <span>Lint off</span>
                        )}
                    </div>
                    <div className="flex items-center gap-3.5">
                        <span>
                            Ln {cursor.line}, Col {cursor.column}
                            {cursor.selected > 0 && ` (${cursor.selected} selected)`}
                        </span>
                        <span>Spaces: 2</span>
                        <span>UTF-8</span>
                        <span>{language.toUpperCase()}</span>
                    </div>
                </div>
            )}
        </div>
    );
}
