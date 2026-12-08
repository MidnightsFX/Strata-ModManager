import { useEffect, useRef, useState } from "react";
import { AlertTriangle, CheckCircle2, Wand2, XCircle } from "lucide-react";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import { json } from "@codemirror/lang-json";
import { yaml } from "@codemirror/lang-yaml";
import { bracketMatching, foldGutter, foldKeymap, HighlightStyle, indentOnInput, indentUnit, StreamLanguage, syntaxHighlighting } from "@codemirror/language";
import { json as json5 } from "@codemirror/legacy-modes/mode/javascript";
import { toml } from "@codemirror/legacy-modes/mode/toml";
import { linter, lintGutter, lintKeymap, openLintPanel, type Diagnostic } from "@codemirror/lint";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import { Annotation, EditorState, type Extension } from "@codemirror/state";
import { drawSelection, EditorView, highlightActiveLine, highlightActiveLineGutter, highlightSpecialChars, keymap, lineNumbers } from "@codemirror/view";
import { tags as t } from "@lezer/highlight";
import { useShell } from "../shell/store";
import { checkable, formatText, indentOf, langOf, problems, type Lang, type Problem } from "./configText";

/** `[Section]`, `key = value` and `#` or `;` comment lines: BepInEx .cfg, .ini and .properties. */
const ini = StreamLanguage.define<{ value: boolean }>({
  name: "ini",
  startState: () => ({ value: false }),
  token(stream, state) {
    if (stream.sol()) state.value = false;
    if (stream.eatSpace()) return null;
    if (!state.value) {
      const first = stream.column() === stream.indentation();
      if (first && /[#;]/.test(stream.peek() ?? "")) {
        stream.skipToEnd();
        return "comment";
      }
      if (first && stream.peek() === "[") {
        stream.skipToEnd();
        return "heading";
      }
      if (stream.match(/^[^=]+(?==)/)) return "propertyName";
      if (stream.eat("=")) {
        state.value = true;
        return "operator";
      }
      stream.skipToEnd();
      return null;
    }
    if (stream.match(/^[-+]?(\d+\.?\d*|\.\d+)([eE][-+]?\d+)?\s*$/)) return "number";
    if (stream.match(/^(true|false)\s*$/i)) return "bool";
    stream.skipToEnd();
    return "string";
  },
  languageData: { commentTokens: { line: "#" } },
});

const LANGUAGES: Record<Lang, () => Extension> = {
  json: () => json(),
  json5: () => StreamLanguage.define(json5),
  yaml: () => yaml(),
  ini: () => ini,
  toml: () => StreamLanguage.define(toml),
};

const NAMES: Record<Lang, string> = { json: "JSON", json5: "JSON5", yaml: "YAML", ini: "INI", toml: "TOML" };

const highlight = HighlightStyle.define([
  { tag: [t.propertyName, t.variableName], color: "var(--syn-key)" },
  { tag: [t.string, t.content], color: "var(--syn-string)" },
  { tag: t.number, color: "var(--syn-number)" },
  { tag: [t.bool, t.null, t.atom], color: "var(--syn-atom)" },
  { tag: t.comment, color: "var(--text-faint)", fontStyle: "italic" },
  { tag: t.heading, color: "var(--accent)", fontWeight: "600" },
  { tag: [t.labelName, t.typeName, t.meta, t.keyword, t.special(t.string)], color: "var(--syn-meta)" },
  { tag: [t.separator, t.punctuation, t.brace, t.squareBracket, t.operator], color: "var(--text-dim)" },
]);

const theme = EditorView.theme(
  {
    "&": { height: "100%", fontSize: "12px", color: "var(--text)", backgroundColor: "var(--well)" },
    "&.cm-focused": { outline: "none" },
    ".cm-scroller": { fontFamily: "var(--mono)", lineHeight: "1.5" },
    ".cm-content": { caretColor: "var(--text)" },
    ".cm-cursor, .cm-dropCursor": { borderLeftColor: "var(--text)" },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection": { backgroundColor: "var(--selected-strong)" },
    ".cm-gutters": { backgroundColor: "var(--well)", color: "var(--text-faint)", border: "none" },
    ".cm-activeLine": { backgroundColor: "rgba(255, 255, 255, 0.035)" },
    ".cm-activeLineGutter": { backgroundColor: "transparent", color: "var(--text-dim)" },
    ".cm-selectionMatch": { backgroundColor: "rgba(255, 255, 255, 0.08)" },
    ".cm-searchMatch": { backgroundColor: "rgba(233, 185, 73, 0.22)", outline: "1px solid rgba(233, 185, 73, 0.5)" },
    ".cm-searchMatch.cm-searchMatch-selected": { backgroundColor: "rgba(233, 185, 73, 0.45)" },
    "&.cm-focused .cm-matchingBracket": { backgroundColor: "rgba(255, 255, 255, 0.12)", outline: "none" },
    ".cm-foldPlaceholder": { backgroundColor: "var(--panel-3)", border: "none", color: "var(--text-dim)" },
    ".cm-panels": { backgroundColor: "var(--panel-2)", color: "var(--text)" },
    ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--border)" },
    ".cm-panels.cm-panels-top": { borderBottom: "1px solid var(--border)" },
    ".cm-panel input, .cm-panel button": { fontFamily: "var(--font)", fontSize: "12px" },
    ".cm-textfield": { backgroundColor: "var(--bg)", border: "1px solid var(--border-strong)", borderRadius: "5px", color: "var(--text)", padding: "2px 6px" },
    ".cm-button": { backgroundImage: "none", backgroundColor: "var(--panel-3)", border: "1px solid var(--border-strong)", borderRadius: "5px", color: "var(--text)" },
    ".cm-tooltip": { backgroundColor: "var(--panel-3)", border: "1px solid var(--border-strong)", color: "var(--text)" },
    ".cm-diagnostic-error": { borderLeftColor: "var(--error)" },
    ".cm-diagnostic-warning": { borderLeftColor: "var(--warning)" },
    ".cm-panel.cm-panel-lint ul [aria-selected]": { backgroundColor: "var(--selected)" },
  },
  { dark: true },
);

/** Marks the editor taking the parent's text, which is not an edit to report back. */
const fromParent = Annotation.define<boolean>();

// Only a file whose every line ends in CRLF keeps it: CodeMirror would otherwise write LF.
const crlf = (text: string) => text.includes("\r\n") && !/(^|[^\r])\n/.test(text);

// Some mods write a byte order mark. It stays out of the editor, which would show it as a dot, and
// is put back on every edit.
const BOM = "\uFEFF";
const withoutBom = (text: string) => (text.startsWith(BOM) ? text.slice(1) : text);

/** A config file's text with syntax colours for its language; JSON and YAML are also checked as
 * they are typed and can be formatted. */
export default function CodeEditor({ path, value, onChange }: { path: string; value: string; onChange: (text: string) => void }) {
  const lang = langOf(path);
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const bom = useRef("");
  const changed = useRef(onChange);
  changed.current = onChange;
  const [found, setFound] = useState<Problem[] | null>(null);
  /** The file's text, with the line endings it was read with (`doc.toString()` always uses \n). */
  const textOf = (s: EditorState) => bom.current + s.sliceDoc();

  useEffect(() => {
    bom.current = value.startsWith(BOM) ? BOM : "";
    // Checked in the text with \n line endings, where an offset is the same as an editor position.
    const check = (v: EditorView): Diagnostic[] => {
      if (!checkable(lang)) return [];
      const list = problems(lang, v.state.doc.toString());
      setFound(list);
      return list;
    };
    const unit = indentOf(value);
    const v = new EditorView({
      parent: host.current!,
      state: EditorState.create({
        doc: withoutBom(value),
        extensions: [
          lineNumbers(),
          foldGutter(),
          highlightActiveLineGutter(),
          highlightSpecialChars(),
          history(),
          drawSelection(),
          indentOnInput(),
          bracketMatching(),
          highlightActiveLine(),
          highlightSelectionMatches(),
          keymap.of([...defaultKeymap, ...historyKeymap, ...searchKeymap, ...foldKeymap, ...lintKeymap, indentWithTab]),
          syntaxHighlighting(highlight),
          theme,
          lang ? LANGUAGES[lang]() : [],
          indentUnit.of(unit),
          EditorState.tabSize.of(unit === "\t" ? 4 : unit.length),
          crlf(value) ? EditorState.lineSeparator.of("\r\n") : [],
          checkable(lang) ? [linter(check, { delay: 300 }), lintGutter()] : [],
          EditorView.updateListener.of((u) => {
            if (u.docChanged && !u.transactions.some((tr) => tr.annotation(fromParent))) changed.current(textOf(u.state));
          }),
        ],
      }),
    });
    view.current = v;
    return () => {
      v.destroy();
      view.current = null;
    };
    // A new file gets a new editor (the parent keys it by path), so `value` here is its first text.
  }, []);

  useEffect(() => {
    const v = view.current;
    if (v && value !== textOf(v.state)) v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: withoutBom(value) }, annotations: fromParent.of(true) });
  }, [value]);

  const goTo = (p: Problem) => {
    const v = view.current;
    if (!v) return;
    v.dispatch({ selection: { anchor: p.from }, effects: EditorView.scrollIntoView(p.from, { y: "center" }) });
    v.focus();
  };

  const format = () => {
    const v = view.current;
    if (!v || !checkable(lang)) return;
    const text = v.state.sliceDoc();
    try {
      const out = formatText(lang, text);
      if (out === text) useShell.getState().toast("info", "The file is already formatted.");
      else v.dispatch({ changes: { from: 0, to: v.state.doc.length, insert: out } });
    } catch (e) {
      useShell.getState().toast("error", (e as Error).message);
    }
  };

  const errors = found?.filter((p) => p.severity === "error").length ?? 0;
  const first = found?.[0];
  const lineOf = (p: Problem) => view.current?.state.doc.lineAt(Math.min(p.from, view.current.state.doc.length)).number ?? 0;

  // Ctrl+F searches the file here rather than focusing the page's search box.
  const keepFind = (e: React.KeyboardEvent) => {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "f") e.stopPropagation();
  };

  return (
    <div className="code-editor" onKeyDown={keepFind}>
      <div className="code-host" ref={host} />
      {checkable(lang) && (
        <div className="code-status">
          {found && !first && (
            <span className="code-ok">
              <CheckCircle2 size={13} /> Valid {NAMES[lang]}
            </span>
          )}
          {first && (
            <button className={`code-problem ${errors ? "sev-error" : "sev-warning"}`} title="Show this problem" onClick={() => goTo(first)}>
              {errors ? <XCircle size={13} /> : <AlertTriangle size={13} />}
              <span className="ellipsis">
                Line {lineOf(first)}: {first.message}
              </span>
            </button>
          )}
          {found && found.length > 1 && (
            <button className="btn ghost small" title="List every problem (Ctrl+Shift+M)" onClick={() => view.current && openLintPanel(view.current)}>
              {found.length - 1} more
            </button>
          )}
          <span className="grow" />
          <button className="btn ghost small" disabled={errors > 0} title={errors ? "Fix the errors first" : `Indent and space the ${NAMES[lang]} the standard way, keeping every value and comment`} onClick={format}>
            <Wand2 size={13} /> Format
          </button>
        </div>
      )}
    </div>
  );
}
