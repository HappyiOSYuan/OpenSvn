/**
 * Light syntax coloring and word-level diff for the diff view (handoff 2.3 `--syn-*`, 3.4).
 * One pass per line, no multi-line state: good enough for reading a diff, cheap enough to run on visible rows only.
 */

export type SynKind = "k" | "s" | "t" | "c" | "n" | "a";
export interface Seg {
  t: string;
  /** Syntax kind (colors the text). */
  k?: SynKind;
  /** Word-level change (a rounded highlight behind the text). */
  w?: boolean;
}

type Lang = "slash" | "hash" | "dash" | "xml" | "plain";

const EXT_LANG: Record<string, Lang> = {
  java: "slash", kt: "slash", kts: "slash", ts: "slash", tsx: "slash", js: "slash", jsx: "slash", mjs: "slash", vue: "slash",
  go: "slash", rs: "slash", c: "slash", h: "slash", cpp: "slash", cc: "slash", hpp: "slash", cs: "slash", swift: "slash",
  m: "slash", mm: "slash", scala: "slash", php: "slash", css: "slash", scss: "slash", json: "slash", gradle: "slash",
  py: "hash", rb: "hash", sh: "hash", bash: "hash", zsh: "hash", yml: "hash", yaml: "hash", toml: "hash", properties: "hash",
  conf: "hash", ini: "hash", cfg: "hash", pl: "hash", r: "hash", mk: "hash", ps1: "hash",
  sql: "dash", lua: "dash", hs: "dash",
  xml: "xml", html: "xml", htm: "xml", xhtml: "xml", svg: "xml", plist: "xml", pom: "xml",
};

export function langOf(path: string): Lang {
  const name = path.slice(path.lastIndexOf("/") + 1);
  if (name === "Makefile" || name === "Dockerfile") return "hash";
  const ext = name.includes(".") ? name.slice(name.lastIndexOf(".") + 1).toLowerCase() : "";
  return EXT_LANG[ext] ?? "plain";
}

const KEYWORDS = [
  "abstract", "as", "async", "await", "boolean", "break", "byte", "case", "catch", "char", "class", "const", "continue",
  "def", "default", "del", "do", "double", "elif", "else", "enum", "except", "export", "extends", "false", "final", "finally",
  "float", "fn", "for", "from", "func", "function", "if", "implements", "import", "in", "instanceof", "int", "interface", "is",
  "lambda", "let", "long", "match", "mod", "new", "nil", "None", "null", "package", "pass", "private", "protected", "public",
  "pub", "raise", "return", "self", "short", "static", "struct", "super", "switch", "synchronized", "this", "throw", "throws",
  "true", "True", "False", "try", "type", "typeof", "undefined", "use", "val", "var", "void", "volatile", "while", "with",
  "yield", "SELECT", "FROM", "WHERE", "INSERT", "INTO", "UPDATE", "DELETE", "SET", "JOIN", "LEFT", "ON", "AND", "OR", "NOT",
  "GROUP", "BY", "ORDER", "LIMIT", "VALUES", "CREATE", "TABLE", "INDEX", "ALTER", "DROP", "NULL", "AS", "IN", "IS", "LIKE",
];
const KW = KEYWORDS.join("|");

const COMMENT: Record<Lang, string> = {
  slash: String.raw`\/\/.*$|\/\*.*?\*\/|\/\*.*$`,
  hash: String.raw`#.*$`,
  dash: String.raw`--.*$|\/\*.*?\*\/`,
  xml: String.raw`<!--.*?-->|<!--.*$`,
  plain: "(?!)",
};

const cache = new Map<Lang, RegExp>();
function scanner(lang: Lang): RegExp {
  let re = cache.get(lang);
  if (!re) {
    // groups: 1 comment, 2 string, 3 annotation, 4 number, 5 keyword, 6 type, 7 yaml / properties key
    const key = lang === "hash" ? String.raw`|^(\s*[\w.\-/]+)(?=\s*[:=])` : "";
    re = new RegExp(
      `(${COMMENT[lang]})|("(?:[^"\\\\]|\\\\.)*"?|'(?:[^'\\\\]|\\\\.)*'?|\`[^\`]*\`?)|(@[A-Za-z_][\\w.]*)|(\\b\\d[\\d_.]*[LlFfDdxX]?\\b)|(\\b(?:${KW})\\b)|(\\b[A-Z][A-Za-z0-9_]*[a-z][A-Za-z0-9_]*\\b)${key}`,
      "g",
    );
    cache.set(lang, re);
  }
  re.lastIndex = 0;
  return re;
}
const KIND_OF_GROUP: SynKind[] = ["c", "s", "a", "n", "k", "t", "t"];

/** Syntax ranges of one line. */
export function highlight(text: string, lang: Lang): { s: number; e: number; k: SynKind }[] {
  if (lang === "plain" || text.length === 0 || text.length > 600) return [];
  const out: { s: number; e: number; k: SynKind }[] = [];
  const re = scanner(lang);
  let m: RegExpExecArray | null;
  while ((m = re.exec(text))) {
    if (m[0].length === 0) {
      re.lastIndex++;
      continue;
    }
    let g = 1;
    while (g <= 7 && m[g] === undefined) g++;
    if (g > 7) continue;
    // key group matches leading space: keep the color on the key only
    const lead = g === 7 ? m[0].length - m[0].trimStart().length : 0;
    out.push({ s: m.index + lead, e: m.index + m[0].length, k: KIND_OF_GROUP[g - 1] });
  }
  return out;
}

const TOKEN = /\s+|\w+|[^\s\w]/g;

/** Character ranges of `a` that differ from `b` (token-level LCS; null when the lines are too long to compare). */
export function wordRanges(a: string, b: string): [number, number][] | null {
  if (a === b) return [];
  const ta = a.match(TOKEN) ?? [];
  const tb = b.match(TOKEN) ?? [];
  if (ta.length > 160 || tb.length > 160) return null;
  const n = ta.length;
  const m = tb.length;
  const dp: Uint16Array[] = Array.from({ length: n + 1 }, () => new Uint16Array(m + 1));
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) dp[i][j] = ta[i] === tb[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
  }
  const keep = new Array<boolean>(n).fill(false);
  let i = 0;
  let j = 0;
  while (i < n && j < m) {
    if (ta[i] === tb[j]) {
      keep[i] = true;
      i++;
      j++;
    } else if (dp[i + 1][j] >= dp[i][j + 1]) i++;
    else j++;
  }
  const out: [number, number][] = [];
  let pos = 0;
  for (let k = 0; k < n; k++) {
    const end = pos + ta[k].length;
    if (!keep[k] && !/^\s+$/.test(ta[k])) {
      const last = out[out.length - 1];
      if (last && last[1] === pos) last[1] = end;
      else out.push([pos, end]);
    }
    pos = end;
  }
  // everything changed: a highlight over the whole line says nothing
  if (out.length === 1 && out[0][0] === 0 && out[0][1] >= a.length) return [];
  return out;
}

/** Cut a line at every syntax and word boundary. */
export function segments(text: string, lang: Lang, pair?: string): Seg[] {
  if (text.length === 0) return [];
  const syn = highlight(text, lang);
  const words = pair !== undefined ? wordRanges(text, pair) ?? [] : [];
  if (!syn.length && !words.length) return [{ t: text }];
  const cuts = new Set<number>([0, text.length]);
  for (const r of syn) {
    cuts.add(r.s);
    cuts.add(r.e);
  }
  for (const [s, e] of words) {
    cuts.add(s);
    cuts.add(e);
  }
  const pts = [...cuts].sort((x, y) => x - y);
  const segs: Seg[] = [];
  for (let i = 0; i < pts.length - 1; i++) {
    const s = pts[i];
    const e = pts[i + 1];
    const seg: Seg = { t: text.slice(s, e) };
    const k = syn.find((r) => r.s <= s && r.e >= e);
    if (k) seg.k = k.k;
    if (words.some(([ws, we]) => ws <= s && we >= e)) seg.w = true;
    segs.push(seg);
  }
  return segs;
}
