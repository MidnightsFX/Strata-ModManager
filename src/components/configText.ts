import { format as formatJsonEdits, applyEdits, parse as parseJson, printParseErrorCode, visit } from "jsonc-parser";
import { CST, isCollection, isNode, Lexer, parseAllDocuments, visit as visitYaml, type Document } from "yaml";

export type Lang = "json" | "json5" | "yaml" | "ini" | "toml";

const BY_EXTENSION: Record<string, Lang> = { json: "json", json5: "json5", yml: "yaml", yaml: "yaml", cfg: "ini", ini: "ini", properties: "ini", toml: "toml" };

/** The language of a settings file, by its extension; null for plain text. */
export function langOf(path: string): Lang | null {
  return BY_EXTENSION[path.slice(path.lastIndexOf(".") + 1).toLowerCase()] ?? null;
}

/** Whether Strata can check and format files of the language. JSON5 is left out: its unquoted
 * keys and single quotes would read as errors to a JSON parser. */
export const checkable = (lang: Lang | null): lang is "json" | "yaml" => lang === "json" || lang === "yaml";

export interface Problem {
  from: number;
  to: number;
  severity: "error" | "warning";
  message: string;
}

const JSON_ERRORS: Record<string, string> = {
  InvalidSymbol: "Unexpected character",
  InvalidNumberFormat: "Not a valid number",
  PropertyNameExpected: "Expected a property name in double quotes",
  ValueExpected: "Expected a value",
  ColonExpected: "Expected a colon after the property name",
  CommaExpected: "Expected a comma",
  CloseBraceExpected: "Expected a closing }",
  CloseBracketExpected: "Expected a closing ]",
  EndOfFileExpected: "Expected the end of the file",
  UnexpectedEndOfComment: "The comment is not closed",
  UnexpectedEndOfString: "The string is not closed",
  UnexpectedEndOfNumber: "The number is cut off",
  InvalidUnicode: "Not a valid \\u escape",
  InvalidEscapeCharacter: "Not a valid escape character",
  InvalidCharacter: "Control characters must be escaped in a string",
};

// Many mods' JSON readers (Newtonsoft.Json, lenient Gson) accept comments and trailing commas, so
// they are warnings rather than errors.
function jsonProblems(text: string): Problem[] {
  const out: Problem[] = [];
  let comma: number | null = null;
  let commented = false;
  const closed = () => {
    if (comma !== null) out.push({ from: comma, to: comma + 1, severity: "warning", message: "Trailing commas are not standard JSON; some mods cannot read them" });
    comma = null;
  };
  const value = () => {
    comma = null;
  };
  visit(
    text,
    {
      onObjectBegin: value,
      onArrayBegin: value,
      onObjectProperty: value,
      onLiteralValue: value,
      onObjectEnd: closed,
      onArrayEnd: closed,
      onSeparator: (ch, offset) => {
        comma = ch === "," ? offset : null;
      },
      onComment: (offset, length) => {
        if (!commented) out.push({ from: offset, to: offset + length, severity: "warning", message: "Comments are not standard JSON; some mods cannot read files with them" });
        commented = true;
      },
      onError: (code, offset, length) => out.push({ from: offset, to: offset + length, severity: "error", message: JSON_ERRORS[printParseErrorCode(code)] ?? printParseErrorCode(code) }),
    },
    { allowTrailingComma: true },
  );
  return out;
}

function yamlProblems(text: string): Problem[] {
  return parseAllDocuments(text, { prettyErrors: false }).flatMap((d) => [
    ...d.errors.map((e) => ({ from: e.pos[0], to: e.pos[1], severity: "error" as const, message: e.message })),
    // A mod's own types (YamlDotNet's `!Type`) are tags the parser does not know.
    ...d.warnings.filter((w) => w.code !== "TAG_RESOLVE_FAILED").map((w) => ({ from: w.pos[0], to: w.pos[1], severity: "warning" as const, message: w.message })),
  ]);
}

/** Problems in a JSON or YAML file's text, by offset in it. */
export function problems(lang: "json" | "yaml", text: string): Problem[] {
  return (lang === "json" ? jsonProblems : yamlProblems)(text).map((p) => ({ ...p, from: Math.min(p.from, text.length), to: Math.min(Math.max(p.to, p.from + 1), text.length) }));
}

/** The file's indent: a tab, or the smallest number of spaces a line starts with. */
export function indentOf(text: string): string {
  let least = 0;
  for (const m of text.matchAll(/^([ \t]+)\S/gm)) {
    if (m[1][0] === "\t") return "\t";
    if (!least || m[1].length < least) least = m[1].length;
  }
  return " ".repeat(least >= 2 && least <= 8 ? least : 2);
}

/** Whether a YAML file indents a list under its key (`key:` then `  - a`) rather than starting it
 * at the key's own column, as YamlDotNet writes it. */
function indentsLists(text: string): boolean {
  let under = 0;
  let level = 0;
  const lines = text.split("\n");
  lines.forEach((line, i) => {
    const item = /^( *)- /.exec(line);
    if (!item) return;
    let j = i - 1;
    while (j >= 0 && /^\s*(#.*)?$/.test(lines[j])) j--;
    const key = j >= 0 ? /^( *)[^\s#-][^#]*:\s*(#.*)?$/.exec(lines[j]) : null;
    if (!key) return;
    if (key[1].length === item[1].length) level++;
    else if (key[1].length < item[1].length) under++;
  });
  return under >= level;
}

// Parsed with the failsafe schema every value stays a string as written, so writing it back
// cannot turn `0755` into `755`, round a Steam ID, or rewrite `True` as `true`.
const yamlDocs = (text: string) => parseAllDocuments(text, { schema: "failsafe", prettyErrors: false });

/** A comment after a key whose value is a list or map (`key: # note`) is read as the value's first
 * comment, which the writer would put on a line of its own: this puts it back after the key. */
function keepKeyComments(doc: Document, text: string) {
  visitYaml(doc, {
    Pair(_, pair) {
      const { key, value } = pair;
      if (!isCollection(value) || !value.commentBefore || !isNode(key) || !key.range || key.comment) return;
      if (!/^[ \t]*:[ \t]+#/.test(text.slice(key.range[1]))) return;
      const [first, ...rest] = value.commentBefore.split("\n");
      key.comment = first;
      value.commentBefore = rest.length ? rest.join("\n") : undefined;
    },
  });
}

function formatYaml(text: string, indent: string): string {
  if (indent === "\t") throw new Error("YAML cannot be indented with tabs.");
  const docs = yamlDocs(text);
  if (docs.some((d) => d.errors.length)) throw new Error("Fix the errors in the file first.");
  // The writer drops the comments of a document that holds nothing else.
  if (docs.every((d) => d.contents == null)) return text;
  const indentSeq = indentsLists(text);
  return docs
    .map((d) => {
      keepKeyComments(d, text);
      return d.toString({ indent: indent.length, indentSeq, lineWidth: 0, minContentWidth: 0 });
    })
    .join("");
}

/** Whether two texts of a file hold the same values and comments. */
function same(lang: "json" | "yaml", a: string, b: string): boolean {
  if (lang === "json") return !jsonProblems(b).some((p) => p.severity === "error") && JSON.stringify(parseJson(a)) === JSON.stringify(parseJson(b));
  const [da, db] = [yamlDocs(a), yamlDocs(b)];
  const values = (ds: typeof da) => JSON.stringify(ds.map((d) => d.toJS()));
  const comments = (s: string) =>
    [...new Lexer().lex(s)]
      .filter((t) => CST.tokenType(t) === "comment")
      .map((t) => t.trimEnd())
      .sort()
      .join("\n");
  return !db.some((d) => d.errors.length) && values(da) === values(db) && comments(a) === comments(b);
}

/** The text of a JSON or YAML file, indented and spaced the standard way. JSON only has its
 * whitespace changed. Throws when the file has errors or cannot be formatted safely. */
export function formatText(lang: "json" | "yaml", text: string): string {
  const eol = text.includes("\r\n") ? "\r\n" : "\n";
  // The YAML parser keeps the \r of a CRLF line in a comment's text.
  const lf = text.replace(/\r\n/g, "\n");
  const indent = indentOf(lf);
  let out: string;
  if (lang === "json") {
    if (jsonProblems(lf).some((p) => p.severity === "error")) throw new Error("Fix the errors in the file first.");
    out = applyEdits(lf, formatJsonEdits(lf, undefined, { insertSpaces: indent !== "\t", tabSize: indent === "\t" ? 4 : indent.length, eol: "\n" }));
  } else {
    out = formatYaml(lf, indent);
  }
  out = (out.replace(/\n+$/, "") + (lf.endsWith("\n") ? "\n" : "")).replace(/\n/g, eol);
  if (!same(lang, text, out)) throw new Error("Strata could not format this file without changing it.");
  return out;
}
