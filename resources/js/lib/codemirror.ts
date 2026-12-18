import { yaml } from '@codemirror/lang-yaml';
import { HighlightStyle, indentUnit, StreamLanguage, syntaxHighlighting } from '@codemirror/language';
import { sqlite } from '@codemirror/legacy-modes/mode/sql';
import { toml } from '@codemirror/legacy-modes/mode/toml';
import { type Diagnostic, linter, lintGutter } from '@codemirror/lint';
import { type Extension, Prec, RangeSetBuilder } from '@codemirror/state';
import {
    Decoration,
    type DecorationSet,
    EditorView,
    MatchDecorator,
    ViewPlugin,
    type ViewUpdate,
} from '@codemirror/view';
import { tags } from '@lezer/highlight';
import { load, YAMLException } from 'js-yaml';

export type CodeLanguage = 'yaml' | 'toml' | 'sql';

// Colours follow the app's card surface; the app marks dark mode with `.dark` on the root element.
const theme = EditorView.theme({
    '&': {
        '--vsc-bg': 'var(--card)',
        '--vsc-fg': '#27272a',
        '--vsc-line-number': 'rgba(0, 0, 0, 0.28)',
        '--vsc-line-number-active': 'rgba(0, 0, 0, 0.7)',
        '--vsc-line-border': 'transparent',
        '--vsc-active-line': 'rgba(0, 0, 0, 0.035)',
        '--vsc-selection': 'rgba(59, 130, 246, 0.25)',
        '--vsc-selection-inactive': 'rgba(0, 0, 0, 0.07)',
        '--vsc-guide': 'rgba(0, 0, 0, 0.08)',
        '--vsc-widget': 'var(--card)',
        '--vsc-widget-border': 'var(--border)',
        '--vsc-key': '#2563eb',
        '--vsc-string': '#0f766e',
        '--vsc-number': '#c2410c',
        '--vsc-constant': '#7c3aed',
        '--vsc-comment': '#9a9aa3',
        '--vsc-type': '#0e7490',
        height: '100%',
        fontSize: '12.5px',
        color: 'var(--vsc-fg)',
        backgroundColor: 'var(--vsc-bg)',
    },
    '.dark &': {
        '--vsc-fg': '#d4d4d8',
        '--vsc-line-number': 'rgba(255, 255, 255, 0.22)',
        '--vsc-line-number-active': 'rgba(255, 255, 255, 0.65)',
        '--vsc-active-line': 'rgba(255, 255, 255, 0.04)',
        '--vsc-selection': 'rgba(96, 165, 250, 0.28)',
        '--vsc-selection-inactive': 'rgba(255, 255, 255, 0.08)',
        '--vsc-guide': 'rgba(255, 255, 255, 0.07)',
        '--vsc-key': '#7cb4ff',
        '--vsc-string': '#7fd6b4',
        '--vsc-number': '#f0a070',
        '--vsc-constant': '#c4a5ff',
        '--vsc-comment': '#71717a',
        '--vsc-type': '#5fd0e6',
    },
    '&.cm-focused': { outline: 'none' },
    '.cm-scroller': {
        fontFamily:
            "'Cascadia Code', 'Cascadia Mono', Consolas, 'JetBrains Mono', Menlo, 'DejaVu Sans Mono', monospace",
        lineHeight: '20px',
    },
    '.cm-content': { caretColor: 'var(--vsc-fg)' },
    '.cm-cursor': { borderLeft: '1.5px solid var(--vsc-fg)' },
    '.cm-gutters': {
        backgroundColor: 'var(--vsc-bg)',
        color: 'var(--vsc-line-number)',
        border: 'none',
    },
    '.cm-lineNumbers .cm-gutterElement': {
        minWidth: '40px',
        padding: '0 10px 0 12px',
    },
    '.cm-activeLine': { backgroundColor: 'var(--vsc-active-line)' },
    '.cm-activeLineGutter': {
        backgroundColor: 'var(--vsc-active-line)',
        color: 'var(--vsc-line-number-active)',
    },
    '.cm-selectionBackground': {
        backgroundColor: 'var(--vsc-selection-inactive)',
    },
    '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground': {
        backgroundColor: 'var(--vsc-selection)',
    },
    '.cm-selectionMatch': {
        backgroundColor: 'color-mix(in srgb, var(--vsc-selection) 55%, transparent)',
    },
    '&.cm-focused .cm-matchingBracket, .cm-matchingBracket': {
        backgroundColor: 'var(--vsc-selection)',
        outline: 'none',
    },
    '.cm-indent-guides': {
        backgroundImage: 'repeating-linear-gradient(to right, var(--vsc-guide) 0 1px, transparent 1px 2ch)',
        backgroundSize: 'calc(var(--indent) * 1ch) 100%',
        // Matches the left padding of `.cm-line`.
        backgroundPosition: '6px 0',
        backgroundRepeat: 'no-repeat',
    },
    '.cm-panels, .cm-tooltip': {
        backgroundColor: 'var(--vsc-widget)',
        color: 'var(--vsc-fg)',
        borderColor: 'var(--vsc-widget-border)',
    },
    '.cm-textfield, .cm-button': {
        backgroundColor: 'var(--vsc-bg)',
        backgroundImage: 'none',
        color: 'var(--vsc-fg)',
        border: '1px solid var(--vsc-widget-border)',
    },
});

const highlight = HighlightStyle.define([
    {
        tag: [tags.propertyName, tags.definition(tags.propertyName)],
        color: 'var(--vsc-key)',
    },
    // YAML's unquoted scalars are tagged as content; VS Code colours them as strings.
    {
        tag: [tags.content, tags.string, tags.special(tags.string)],
        color: 'var(--vsc-string)',
    },
    { tag: tags.number, color: 'var(--vsc-number)' },
    {
        tag: [tags.bool, tags.null, tags.atom, tags.keyword],
        color: 'var(--vsc-constant)',
    },
    { tag: [tags.labelName, tags.typeName], color: 'var(--vsc-type)' },
    { tag: tags.comment, color: 'var(--vsc-comment)' },
]);

// Highest precedence nests the mark inside the syntax highlighting span, so its colour wins.
function decorations(matcher: MatchDecorator) {
    const plugin = ViewPlugin.fromClass(
        class {
            decorations;
            constructor(view: EditorView) {
                this.decorations = matcher.createDeco(view);
            }
            update(update: ViewUpdate) {
                this.decorations = matcher.updateDeco(update, this.decorations);
            }
        },
        { decorations: (value) => value.decorations },
    );
    return Prec.highest(plugin);
}

// The YAML grammar does not tell numbers and booleans apart from other plain scalars.
const yamlScalar = (pattern: string, color: string) =>
    decorations(
        new MatchDecorator({
            regexp: new RegExp(`(?<=^\\s*(?:-\\s+)?(?:[^#'"]*?:\\s+)?)(?:${pattern})(?=\\s*(?:#|$))`, 'g'),
            decoration: Decoration.mark({
                attributes: { style: `color: var(${color})` },
            }),
        }),
    );

const yamlScalars = [
    yamlScalar('-?\\d+(?:\\.\\d+)?', '--vsc-number'),
    yamlScalar('true|false|null|~', '--vsc-constant'),
];

const placeholderMatcher = new MatchDecorator({
    regexp: /\{\{[^}]*\}\}/g,
    decoration: Decoration.mark({
        class: 'bg-amber-500/15 text-amber-700 dark:bg-[#ffa657]/20 dark:text-[#ffa657]',
    }),
});

const templatePlaceholders = decorations(placeholderMatcher);

function indentOf(view: EditorView, number: number): number {
    // A blank line continues the guides of the block around it, so look ahead for the next text.
    for (let next = number; next <= view.state.doc.lines; next++) {
        const { text } = view.state.doc.line(next);
        if (text.trim()) return text.length - text.trimStart().length;
    }
    return 0;
}

function buildIndentGuides(view: EditorView): DecorationSet {
    const guides = new RangeSetBuilder<Decoration>();
    for (const { from, to } of view.visibleRanges) {
        for (let position = from; position <= to;) {
            const line = view.state.doc.lineAt(position);
            const indent = indentOf(view, line.number);
            if (indent > 0) {
                guides.add(
                    line.from,
                    line.from,
                    Decoration.line({
                        class: 'cm-indent-guides',
                        attributes: { style: `--indent: ${indent}` },
                    }),
                );
            }
            position = line.to + 1;
        }
    }
    return guides.finish();
}

const indentGuides = ViewPlugin.fromClass(
    class {
        decorations;
        constructor(view: EditorView) {
            this.decorations = buildIndentGuides(view);
        }
        update(update: ViewUpdate) {
            if (update.docChanged || update.viewportChanged) this.decorations = buildIndentGuides(update.view);
        }
    },
    { decorations: (plugin) => plugin.decorations },
);

function yamlDiagnostics(view: EditorView): Diagnostic[] {
    try {
        load(view.state.doc.toString());
        return [];
    } catch (error) {
        if (!(error instanceof YAMLException)) throw error;
        const from = Math.min(error.mark?.position ?? 0, view.state.doc.length);
        return [
            {
                from,
                to: view.state.doc.lineAt(from).to,
                severity: 'error',
                message: error.reason,
            },
        ];
    }
}

export function codeExtensions(language: CodeLanguage): Extension[] {
    return [
        language === 'toml' ? StreamLanguage.define(toml) : language === 'sql' ? StreamLanguage.define(sqlite) : yaml(),
        indentUnit.of('  '),
        theme,
        syntaxHighlighting(highlight),
        language === 'yaml' ? yamlScalars : [],
        templatePlaceholders,
        indentGuides,
    ];
}

export const yamlLint: Extension = [linter(yamlDiagnostics), lintGutter()];
