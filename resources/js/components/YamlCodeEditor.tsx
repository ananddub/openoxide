import { diagnosticCount } from '@codemirror/lint';
import { Prec } from '@codemirror/state';
import { type EditorView, keymap, type ViewUpdate } from '@codemirror/view';
import CodeMirror from '@uiw/react-codemirror';
import { CircleCheck, CircleX, Lock } from 'lucide-react';
import { type KeyboardEvent, type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { type CodeLanguage, codeExtensions, yamlLint } from '../lib/codemirror';
import { cn } from '../lib/utils';

export type { CodeLanguage };

interface YamlCodeEditorProps {
    value: string;
    onChange?: (value: string) => void;
    onSave?: () => void;
    readOnly?: boolean;
    /** Floating hint shown when someone tries to edit while read-only. */
    readOnlyHint?: string;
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
    readOnlyHint,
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

    const [hintVisible, setHintVisible] = useState(false);
    const hintTimer = useRef<ReturnType<typeof setTimeout>>(undefined);
    const [hintPosition, setHintPosition] = useState({ left: 16, top: 12 });
    const containerRef = useRef<HTMLDivElement>(null);
    const hintRef = useRef<HTMLDivElement>(null);
    const viewRef = useRef<EditorView | null>(null);
    const pointerRef = useRef<{ x: number; y: number } | null>(null);
    const showHint = useCallback(() => {
        const container = containerRef.current;
        const hint = hintRef.current;
        if (container && hint) {
            const bounds = container.getBoundingClientRect();
            const view = viewRef.current;
            const caret = view?.coordsAtPos(view.state.selection.main.head);
            const pointer = pointerRef.current;
            const anchor = caret ?? (pointer ? { left: pointer.x, top: pointer.y, bottom: pointer.y } : null);
            if (anchor) {
                const gap = 8;
                const margin = 8;
                const { offsetWidth: width, offsetHeight: height } = hint;
                const left = anchor.left - bounds.left - width / 2;
                let top = anchor.top - bounds.top - height - gap;
                if (top < margin) top = anchor.bottom - bounds.top + gap;
                setHintPosition({
                    left: Math.max(margin, Math.min(left, bounds.width - width - margin)),
                    top: Math.max(margin, Math.min(top, bounds.height - height - margin)),
                });
            }
        }
        setHintVisible(true);
        clearTimeout(hintTimer.current);
        hintTimer.current = setTimeout(() => setHintVisible(false), 2600);
    }, []);
    useEffect(() => () => clearTimeout(hintTimer.current), []);
    const attemptsEdit = (event: KeyboardEvent<HTMLDivElement>) => {
        if (!readOnly || !readOnlyHint) return;
        const typing = event.key.length === 1 && !event.ctrlKey && !event.metaKey && !event.altKey;
        const pasteOrCut = (event.ctrlKey || event.metaKey) && ['v', 'x'].includes(event.key.toLowerCase());
        if (typing || pasteOrCut || ['Enter', 'Backspace', 'Delete', 'Tab'].includes(event.key)) showHint();
    };
    const hintHandlers =
        readOnly && readOnlyHint
            ? { onKeyDown: attemptsEdit, onPaste: showHint, onCut: showHint, onDrop: showHint }
            : {};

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
                        key: language === 'sql' ? 'Mod-Enter' : 'Mod-s',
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
            <div
                ref={containerRef}
                className="relative min-h-0 flex-1"
                onPointerDown={(event) => (pointerRef.current = { x: event.clientX, y: event.clientY })}
                {...hintHandlers}
            >
                {readOnlyHint && (
                    <div
                        ref={hintRef}
                        role="status"
                        style={hintPosition}
                        className={cn(
                            'pointer-events-none absolute z-10 flex max-w-sm items-center gap-2 rounded-lg border border-border/80 bg-popover px-3 py-2 text-xs font-medium text-popover-foreground shadow-lg transition-opacity duration-150',
                            hintVisible && readOnly ? 'opacity-100' : 'opacity-0',
                        )}
                    >
                        <Lock className="size-3.5 shrink-0 text-amber-600 dark:text-amber-400" />
                        {readOnlyHint}
                    </div>
                )}
                <CodeMirror
                    value={value}
                    onChange={onChange}
                    onUpdate={hasStatusBar ? trackCursor : undefined}
                    onCreateEditor={(view) => (viewRef.current = view)}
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
