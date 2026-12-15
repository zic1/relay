/**
 * A small syntax highlighter for code blocks in answers. It only splits text into tokens
 * (comments, strings, numbers, keywords); rendering stays plain React text, so nothing in an
 * answer is ever interpreted as markup. Unknown languages and very long blocks stay plain.
 */

export type TokenKind = "plain" | "comment" | "string" | "number" | "keyword" | "literal" | "tag";

export interface Token {
  kind: TokenKind;
  text: string;
}

interface Grammar {
  line?: string[];
  block?: Array<[string, string]>;
  /** Quote characters; a backslash escapes inside them. */
  quotes: string;
  keywords: Set<string>;
  literals?: Set<string>;
  caseInsensitive?: boolean;
  /** `<tag` and `</tag` names (HTML, XML, JSX-ish markup). */
  tags?: boolean;
  /** Names may contain hyphens (CSS properties, markup attributes). */
  hyphens?: boolean;
}

const words = (s: string) => new Set(s.split(/\s+/).filter(Boolean));

const C_LITERALS = words("true false null undefined nil None True False NaN Infinity");

const C_LIKE: Grammar = {
  line: ["//"],
  block: [["/*", "*/"]],
  quotes: `"'\``,
  literals: C_LITERALS,
  keywords: words(`
    abstract as async await break case catch class const continue crate debugger declare def default defer delete do dyn
    else enum export extends extern final finally fn for from func function go goto if impl implements import in
    instanceof interface internal is let loop match mod module mut namespace new override package private protected
    pub public readonly ref return select self Self static struct super switch this throw throws trait try type typeof
    unsafe use using var virtual void volatile where while with yield
    int long short char float double bool boolean string usize isize u8 u16 u32 u64 i8 i16 i32 i64 f32 f64 str
  `),
};

const HASH: Grammar = {
  line: ["#"],
  quotes: `"'\``,
  literals: C_LITERALS,
  keywords: words(`
    and as assert async await begin break case class continue def del do done elif else elsif end ensure esac except
    export fi finally for from function global if import in is lambda local module next nonlocal not or pass raise
    rescue retry return select self then unless until when while with yield echo set unset readonly shift
  `),
};

const SQL: Grammar = {
  line: ["--"],
  block: [["/*", "*/"]],
  quotes: `'"`,
  caseInsensitive: true,
  literals: words("null true false"),
  keywords: words(`
    select from where and or not in is like between join inner left right outer full on as group by order having
    limit offset insert into values update set delete create table view index drop alter add column primary key
    foreign references unique default distinct union all case when then else end with returning exists asc desc
    begin commit rollback transaction if integer text varchar boolean timestamp
  `),
};

const JSON_G: Grammar = { quotes: `"`, keywords: new Set(), literals: words("true false null") };

const CSS: Grammar = {
  block: [["/*", "*/"]],
  quotes: `"'`,
  hyphens: true,
  keywords: words("important media import supports keyframes font-face from to and not only"),
};

const MARKUP: Grammar = { block: [["<!--", "-->"]], quotes: `"'`, keywords: new Set(), tags: true, hyphens: true };

const GRAMMARS: Record<string, Grammar> = {};
for (const l of "js jsx mjs cjs javascript ts tsx typescript java c h cpp cc cxx hpp cs csharp go golang rust rs swift kotlin kt php dart scala groovy".split(" "))
  GRAMMARS[l] = C_LIKE;
for (const l of "py python rb ruby sh bash zsh shell console ps1 powershell pwsh yaml yml toml ini dockerfile makefile r perl".split(" "))
  GRAMMARS[l] = HASH;
for (const l of "sql sqlite postgres postgresql mysql".split(" ")) GRAMMARS[l] = SQL;
for (const l of "json jsonc json5".split(" ")) GRAMMARS[l] = l === "json" ? JSON_G : { ...JSON_G, line: ["//"], block: [["/*", "*/"]] };
for (const l of "css scss less".split(" ")) GRAMMARS[l] = l === "css" ? CSS : { ...CSS, line: ["//"] };
for (const l of "html htm xml svg vue".split(" ")) GRAMMARS[l] = MARKUP;

/** Beyond this, a block is shown plain: highlighting re-runs on every streamed delta. */
const MAX_HIGHLIGHT_CHARS = 40_000;

const IDENT = /[A-Za-z_$][\w$-]*/y;
const NUMBER = /(?:0x[\da-fA-F_]+|0b[01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)[a-zA-Z\d]*/y;
const TAG = /<\/?[A-Za-z][\w:.-]*/y;

export function languageOf(lang: string): string {
  return lang.trim().toLowerCase().split(/[\s{]/)[0] ?? "";
}

/** Grammar keys for file names and extensions that don't match a key themselves. */
const FILE_LANGUAGES: Record<string, string> = {
  mts: "ts",
  cts: "ts",
  hh: "cpp",
  hxx: "cpp",
  psm1: "ps1",
  psd1: "ps1",
  bashrc: "sh",
  zshrc: "sh",
  env: "sh",
  gitignore: "sh",
  lock: "toml",
  dockerfile: "dockerfile",
  makefile: "makefile",
  htm: "html",
  xhtml: "html",
};

/** The grammar to use for a file, from its name; "" when there is none. */
export function languageForPath(path: string): string {
  const name = (path.split("/").pop() ?? "").toLowerCase();
  if (name === "dockerfile" || name.startsWith("dockerfile.")) return "dockerfile";
  if (name === "makefile") return "makefile";
  const ext = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1) : "";
  const key = FILE_LANGUAGES[ext] ?? ext;
  return GRAMMARS[key] ? key : "";
}

/** Splits `text` into tokens. Text longer than `maxChars` stays one plain token. */
export function highlight(lang: string, text: string, maxChars = MAX_HIGHLIGHT_CHARS): Token[] {
  const g = GRAMMARS[languageOf(lang)];
  if (!g || text.length > maxChars) return [{ kind: "plain", text }];
  const out: Token[] = [];
  const push = (kind: TokenKind, s: string) => {
    if (!s) return;
    const last = out[out.length - 1];
    if (last && last.kind === kind) last.text += s;
    else out.push({ kind, text: s });
  };
  let i = 0;
  const n = text.length;
  outer: while (i < n) {
    for (const marker of g.line ?? []) {
      if (text.startsWith(marker, i)) {
        const end = text.indexOf("\n", i);
        const stop = end === -1 ? n : end;
        push("comment", text.slice(i, stop));
        i = stop;
        continue outer;
      }
    }
    for (const [open, close] of g.block ?? []) {
      if (text.startsWith(open, i)) {
        const end = text.indexOf(close, i + open.length);
        const stop = end === -1 ? n : end + close.length;
        push("comment", text.slice(i, stop));
        i = stop;
        continue outer;
      }
    }
    const ch = text[i]!;
    if (g.quotes.includes(ch)) {
      let j = i + 1;
      while (j < n && text[j] !== ch) {
        // Unclosed single-line quotes end at the line break (an apostrophe in prose).
        if (text[j] === "\n" && ch !== "`") break;
        j += text[j] === "\\" ? 2 : 1;
      }
      const stop = Math.min(n, text[j] === ch ? j + 1 : j);
      push("string", text.slice(i, stop));
      i = stop;
      continue;
    }
    if (g.tags && ch === "<") {
      TAG.lastIndex = i;
      const m = TAG.exec(text);
      if (m) {
        push("tag", m[0]);
        i += m[0].length;
        continue;
      }
    }
    if (/\d/.test(ch) && !/[\w$]/.test(text[i - 1] ?? "")) {
      NUMBER.lastIndex = i;
      const m = NUMBER.exec(text);
      if (m) {
        push("number", m[0]);
        i += m[0].length;
        continue;
      }
    }
    if (/[A-Za-z_$]/.test(ch) && !/[\w$]/.test(text[i - 1] ?? "")) {
      IDENT.lastIndex = i;
      const m = IDENT.exec(text);
      if (m) {
        // Hyphens belong to CSS/markup names only; elsewhere stop the word at one.
        const word = g.hyphens ? m[0] : m[0].split("-")[0]!;
        const key = g.caseInsensitive ? word.toLowerCase() : word;
        push(g.literals?.has(key) ? "literal" : g.keywords.has(key) ? "keyword" : "plain", word);
        i += word.length;
        continue;
      }
    }
    push("plain", ch);
    i += 1;
  }
  return out;
}

export const TOKEN_CLASS: Record<TokenKind, string> = {
  plain: "",
  comment: "text-subtle-foreground italic",
  string: "text-success",
  number: "text-warning",
  keyword: "text-primary",
  literal: "text-info",
  tag: "text-info",
};
