// Finds Chinese text that is not translated, and mistakes in the English tables (docs/I18N.md).
//   node scripts/check-i18n.mjs            check the project
//   node scripts/check-i18n.mjs --list f   print the untranslated lines of files whose path contains f
// src/ (not mock, not tests) and electron/ are parsed with typescript and @vue/compiler-sfc;
// core/src (not tests) is read by the small Rust lexer below.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { parse as parseSfc } from "vue/compiler-sfc";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

/** Han characters and Chinese (full width) punctuation. */
const CHINESE = /[\u3000-\u303f\u4e00-\u9fff\uff00-\uffef]/;
const HOLE = /\{([A-Za-z_]\w*)(?:\|[^{}|]*\|[^{}|]*)?\}/g;
/** Looks like a plural but is not `{name|one|many}`. */
const holesOf = (s) => new Set([...s.matchAll(HOLE)].map((m) => m[1]));
const badPlural = (s) => s.replace(HOLE, "").match(/\{[A-Za-z_]\w*\|[^}]*\}?/)?.[0];

// ---- ignore markers ----

/** Lines covered by `i18n-ignore` comments, and the key lists of `i18n-keys` comments. */
function markers(text, problem) {
  const ignored = new Set();
  const keyLists = new Map(); // line -> keys
  const lines = text.split("\n");
  let from = 0;
  lines.forEach((line, i) => {
    const m = line.match(/i18n-(ignore-start|ignore-end|ignore|keys)\b(:?)(.*)$/);
    if (!m) return;
    const n = i + 1;
    const [, kind, colon, rest] = m;
    const reason = rest.replace(/(\*\/|-->)\s*.*$/, "").trim();
    if (kind !== "ignore-end" && (!colon || !reason)) problem(n, `i18n-${kind} needs ": ..." (a reason, or the keys)`);
    if (kind === "ignore-start") from = n;
    else if (kind === "ignore-end") {
      for (let k = from || n; k <= n; k++) ignored.add(k);
      from = 0;
    } else {
      // A comment alone on its line speaks for the next line of code.
      let target = n;
      if (/^\s*(\/\/|\/\*|<!--)/.test(line)) {
        let j = i + 1;
        while (j < lines.length && /^\s*($|\/\/)/.test(lines[j])) j++;
        target = j + 1;
      }
      if (kind === "ignore") ignored.add(n).add(target);
      else keyLists.set(target, [...reason.matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((q) => JSON.parse(`"${q[1]}"`)));
    }
  });
  if (from) problem(from, "i18n-ignore-start without i18n-ignore-end");
  return { ignored, keyLists };
}

// ---- TypeScript ----

const isI18nModule = (spec) => /(^|\/)i18n(\/(core|index)(\.ts)?)?$/.test(spec);
const importsT = (sf) =>
  sf.statements.some(
    (s) => ts.isImportDeclaration(s) && isI18nModule(s.moduleSpecifier.text) && s.importClause?.namedBindings && ts.isNamedImports(s.importClause.namedBindings) && s.importClause.namedBindings.elements.some((e) => e.name.text === "t"),
  );
const literal = (n) => (n && (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) ? n.text : null);
/** Runs later than the module or the component setup: a function body (a defineStore setup runs only once). */
function insideFunction(node) {
  for (let n = node.parent; n; n = n.parent) {
    if (!ts.isFunctionLike(n)) continue;
    const once = n.parent && ts.isCallExpression(n.parent) && ts.isIdentifier(n.parent.expression) && n.parent.expression.text === "defineStore";
    if (!once) return true;
  }
  return false;
}

/**
 * One piece of TypeScript. `out` collects: chinese(line), use({key, line, params}), problem(line, text).
 * `lineAt` maps a line of this piece to a line of the file.
 */
function walkTs(sf, { out, lineAt, hasT, topLevel, keyLists }) {
  const line = (n) => lineAt(sf.getLineAndCharacterOfPosition(n.getStart(sf)).line + 1);
  const chinese = (n, text) => {
    if (CHINESE.test(text)) out.chinese(line(n));
  };
  const visit = (node) => {
    if (hasT && ts.isCallExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === "t") {
      const [first, second, ...more] = node.arguments;
      const at = line(node);
      if (topLevel && !insideFunction(node)) out.problem(at, "t() at the top level is fixed at import time; make it a function, getter or computed");
      let params = null;
      let ctx;
      if (second && ts.isObjectLiteralExpression(second) && second.properties.every((p) => p.name && (ts.isIdentifier(p.name) || ts.isStringLiteral(p.name)))) {
        params = second.properties.map((p) => p.name.text);
        const c = second.properties.find((p) => p.name.text === "ctx");
        if (c) {
          ctx = literal(c.initializer);
          if (ctx === null || ctx === undefined) out.problem(at, "ctx must be a string literal");
        }
      }
      const key = literal(first);
      if (key !== null) out.use({ key, ctx, line: at, params: second ? params : [] });
      else {
        const listed = keyLists.get(at);
        if (listed?.length) for (const k of listed) out.use({ key: k, ctx, line: at, params: null });
        else out.problem(at, 't() needs a string literal; if the key is a variable, list the values: // i18n-keys: "甲", "乙"');
        if (first) visit(first);
      }
      // The values filled in are checked like any other code; the ctx name is not text.
      if (second) visit(second);
      more.forEach(visit);
      return;
    }
    if (ts.isStringLiteral(node) || ts.isNoSubstitutionTemplateLiteral(node) || ts.isRegularExpressionLiteral(node) || ts.isJsxText(node)) chinese(node, node.text);
    else if (node.kind === ts.SyntaxKind.TemplateHead || node.kind === ts.SyntaxKind.TemplateMiddle || node.kind === ts.SyntaxKind.TemplateTail) chinese(node, node.text);
    else if (ts.isIdentifier(node)) chinese(node, node.text);
    ts.forEachChild(node, visit);
  };
  visit(sf);
}

const source = (text) => ts.createSourceFile("x.ts", text, ts.ScriptTarget.Latest, true, ts.ScriptKind.TS);

function checkTs(text, out, m) {
  const sf = source(text);
  walkTs(sf, { out, lineAt: (l) => l, hasT: importsT(sf), topLevel: true, keyLists: m.keyLists });
}

// ---- Vue ----

const NODE = { ELEMENT: 1, TEXT: 2, COMMENT: 3, INTERPOLATION: 5, ATTRIBUTE: 6, DIRECTIVE: 7 };

function checkVue(text, out, m) {
  const { descriptor, errors } = parseSfc(text);
  if (errors.length) out.problem(1, `cannot parse: ${errors[0].message}`);
  let hasT = false;
  for (const block of [descriptor.script, descriptor.scriptSetup]) {
    if (!block) continue;
    const sf = source(block.content);
    const has = importsT(sf);
    hasT ||= has;
    const offset = block.loc.start.line - 1;
    const keyLists = new Map([...m.keyLists].map(([l, keys]) => [l, keys]));
    walkTs(sf, { out, lineAt: (l) => l + offset, hasT: has, topLevel: true, keyLists });
  }

  /** An expression of the template. */
  const expr = (code, line) => {
    let sf = source(`(${code}\n)`);
    if (sf.parseDiagnostics?.length) sf = source(code);
    walkTs(sf, { out, lineAt: (l) => l + line - 1, hasT, topLevel: false, keyLists: m.keyLists });
  };

  const element = (el) => {
    const isT = el.tag === "T";
    let key = null;
    let ctx;
    let params = null;
    for (const p of el.props) {
      const line = p.loc.start.line;
      if (p.type === NODE.ATTRIBUTE) {
        const value = p.value?.content ?? "";
        if (isT && p.name === "k") key = value;
        else if (isT && p.name === "ctx") ctx = value;
        else if (CHINESE.test(value)) out.chinese(line);
        continue;
      }
      const code = p.exp?.loc.source;
      if (!code) continue;
      const bound = p.name === "bind" ? p.arg?.content : undefined;
      if (isT && bound === "k") {
        const sf = source(`(${code})`);
        const e = sf.statements[0]?.expression?.expression;
        key = literal(e);
        if (key === null) {
          const listed = m.keyLists.get(el.loc.start.line);
          if (listed?.length) for (const k of listed) out.use({ key: k, line, params: null });
          else out.problem(line, "<T :k> needs a string literal");
          key = false;
        }
        continue;
      }
      if (isT && bound === "params") {
        const sf = source(`(${code})`);
        const e = sf.statements[0]?.expression?.expression;
        if (e && ts.isObjectLiteralExpression(e)) params = e.properties.map((x) => x.name?.getText(sf));
        else params = undefined;
      }
      if (p.name === "for") expr(code.replace(/^[\s\S]*?\s(in|of)\s/, ""), line);
      else if (p.name !== "slot") expr(code, line);
    }
    if (isT) {
      if (typeof key === "string") {
        const slots = el.children.filter((c) => c.type === NODE.ELEMENT && c.tag === "template").flatMap((c) => c.props.filter((p) => p.name === "slot").map((p) => p.arg?.content));
        out.use({ key, ctx, line: el.loc.start.line, params: params === undefined ? null : [...(params ?? []), ...slots] });
      } else if (key === null) out.problem(el.loc.start.line, "<T> needs k");
    }
  };

  const walk = (node) => {
    if (node.type === NODE.TEXT) {
      // The line of the first Chinese character, not of the newline the text starts with.
      const at = node.content.search(CHINESE);
      if (at >= 0) out.chinese(node.loc.start.line + node.loc.source.slice(0, node.loc.source.search(CHINESE)).split("\n").length - 1);
    } else if (node.type === NODE.INTERPOLATION) expr(node.content.loc.source, node.content.loc.start.line);
    else if (node.type === NODE.ELEMENT) element(node);
    let skip = false;
    for (const child of node.children ?? []) {
      if (child.type === NODE.COMMENT) {
        if (/i18n-ignore:/.test(child.content)) skip = true;
        continue;
      }
      if (child.type === NODE.TEXT && !child.content.trim()) continue;
      if (!skip) walk(child);
      skip = false;
    }
  };
  if (descriptor.template?.ast) walk(descriptor.template.ast);
  for (const style of descriptor.styles) {
    style.content
      .replace(/\/\*[\s\S]*?\*\//g, (c) => c.replace(/[^\n]/g, " "))
      .split("\n")
      .forEach((l, i) => CHINESE.test(l) && out.chinese(style.loc.start.line + i));
  }
}

// ---- Rust ----

/** Strings, names and punctuation with their lines; comments and characters are dropped. */
export function lexRust(text) {
  const tokens = [];
  let i = 0;
  let line = 1;
  const take = (n) => {
    for (let k = 0; k < n; k++) if (text[i + k] === "\n") line++;
    i += n;
  };
  const ESC = { n: "\n", t: "\t", r: "\r", 0: "\0" };
  const rest = (re) => {
    re.lastIndex = i;
    return re.exec(text);
  };
  while (i < text.length) {
    const c = text[i];
    let m;
    if (c === "/" && text[i + 1] === "/") {
      const end = text.indexOf("\n", i);
      take((end < 0 ? text.length : end) - i);
    } else if (c === "/" && text[i + 1] === "*") {
      let depth = 0;
      do {
        if (text.startsWith("/*", i)) depth++, take(2);
        else if (text.startsWith("*/", i)) depth--, take(2);
        else take(1);
      } while (depth && i < text.length);
    } else if ((m = rest(/b?r(#*)"/y))) {
      const close = `"${m[1]}`;
      const start = i + m[0].length;
      const end = text.indexOf(close, start);
      tokens.push({ type: "str", value: text.slice(start, end), line });
      take(end + close.length - i);
    } else if (c === '"' || (c === "b" && text[i + 1] === '"')) {
      const at = line;
      let value = "";
      take(c === "b" ? 2 : 1);
      while (i < text.length && text[i] !== '"') {
        if (text[i] !== "\\") {
          value += text[i];
          take(1);
          continue;
        }
        const e = text[i + 1];
        if (e === "\n") {
          take(2);
          while (/\s/.test(text[i])) take(1);
        } else if (e === "u") {
          const end = text.indexOf("}", i);
          value += String.fromCodePoint(parseInt(text.slice(i + 3, end), 16));
          take(end + 1 - i);
        } else if (e === "x") {
          value += String.fromCharCode(parseInt(text.slice(i + 2, i + 4), 16));
          take(4);
        } else {
          value += ESC[e] ?? e;
          take(2);
        }
      }
      take(1);
      tokens.push({ type: "str", value, line: at });
    } else if ((m = rest(/b?'(\\u\{[0-9a-fA-F]+\}|\\x..|\\.|[^\\'\n])'/y))) {
      tokens.push({ type: "char", value: m[1], line });
      take(m[0].length);
    } else if ((m = rest(/[\p{L}_][\p{L}\p{N}_]*/uy))) {
      tokens.push({ type: "name", value: m[0], line });
      take(m[0].length);
    } else {
      if (!/\s/.test(c)) tokens.push({ type: "punct", value: c, line });
      take(1);
    }
  }
  return tokens;
}

const OPEN = { "(": ")", "[": "]", "{": "}" };
const is = (t, v) => t?.type === "punct" && t.value === v;
/** The index after the bracket that closes the one at `i`. */
function closing(tokens, i) {
  let depth = 0;
  for (; i < tokens.length; i++) {
    const t = tokens[i];
    if (t.type !== "punct") continue;
    if (OPEN[t.value]) depth++;
    else if (t.value === ")" || t.value === "]" || t.value === "}") depth--;
    if (!depth) return i + 1;
  }
  return i;
}

/** Drops `#[cfg(test)]` and `#[test]` items. */
function withoutTests(tokens) {
  const out = [];
  for (let i = 0; i < tokens.length; ) {
    if (!(is(tokens[i], "#") && is(tokens[i + 1], "["))) {
      out.push(tokens[i++]);
      continue;
    }
    const end = closing(tokens, i + 1);
    const names = tokens.slice(i + 2, end - 1).filter((t) => t.type === "name").map((t) => t.value);
    const test = (names[0] === "cfg" && names.includes("test") && !names.includes("not")) || names.at(-1) === "test";
    if (!test) {
      out.push(...tokens.slice(i, end));
      i = end;
      continue;
    }
    i = end;
    while (is(tokens[i], "#")) i = closing(tokens, i + 1);
    // The item ends with its block or with a semicolon.
    while (i < tokens.length && !is(tokens[i], "{") && !is(tokens[i], ";")) i = is(tokens[i], "(") || is(tokens[i], "[") ? closing(tokens, i) : i + 1;
    i = is(tokens[i], "{") ? closing(tokens, i) : i + 1;
  }
  return out;
}

function checkRust(text, out) {
  const tokens = withoutTests(lexRust(text));
  for (let i = 0; i < tokens.length; i++) {
    const t = tokens[i];
    // `tr!(@value …)` is the macro calling itself.
    if (t.type === "name" && t.value === "tr" && is(tokens[i + 1], "!") && is(tokens[i + 2], "(") && !is(tokens[i + 3], "@")) {
      const key = tokens[i + 3];
      const end = closing(tokens, i + 2);
      if (key?.type !== "str") {
        out.problem(t.line, "tr! needs a string literal");
        continue;
      }
      // `name = value` or `name`, at the first level.
      const params = [];
      for (let k = i + 4; k < end - 1; k++) {
        if (OPEN[tokens[k].value] && tokens[k].type === "punct") k = closing(tokens, k) - 1;
        else if (is(tokens[k], ",") && tokens[k + 1]?.type === "name") params.push(tokens[k + 1].value);
      }
      out.use({ key: key.value, line: t.line, params });
      i += 3; // the key is wrapped; the values are looked at like any other code
    } else if (t.type === "str" && CHINESE.test(t.value)) out.chinese(t.line);
    else if (t.type === "name" && CHINESE.test(t.value)) out.chinese(t.line);
    else if (t.type === "char" && CHINESE.test(t.value)) out.chinese(t.line);
  }
}

// ---- tables ----

/** `"中文": "English"` pairs of one src/locales/en file. */
export function tsTable(text) {
  const pairs = [];
  const sf = source(text);
  const visit = (n) => {
    if (ts.isPropertyAssignment(n)) {
      const key = ts.isStringLiteral(n.name) || ts.isIdentifier(n.name) ? n.name.text : null;
      const value = literal(n.initializer);
      if (key !== null && value !== null) pairs.push({ key, value, line: sf.getLineAndCharacterOfPosition(n.getStart(sf)).line + 1 });
    }
    ts.forEachChild(n, visit);
  };
  visit(sf);
  return pairs;
}

/** `("中文", "English")` pairs of one core/src/i18n/en file. */
export function rsTable(text) {
  const tokens = lexRust(text);
  const pairs = [];
  for (let i = 0; i + 3 < tokens.length; i++) {
    const [open, key, comma, value] = tokens.slice(i, i + 4);
    if (is(open, "(") && key.type === "str" && is(comma, ",") && value.type === "str") pairs.push({ key: key.value, value: value.value, line: key.line });
  }
  return pairs;
}

// ---- the whole check ----

/**
 * `files`: [{path, text}] of the sources; `tables`: {ts: [{path, text}], rs: [...]}; `pending`: paths.
 * Returns the errors and the untranslated lines per file.
 */
export function check({ files, tables, pending = [] }) {
  const errors = [];
  const untranslated = new Map();
  const readTables = (list, read) => {
    const all = new Map(); // key -> {value, at}
    for (const f of list) {
      for (const p of read(f.text)) {
        const at = `${f.path}:${p.line}`;
        const old = all.get(p.key);
        if (old && old.value !== p.value) errors.push(`${at}: "${p.key}" has another translation at ${old.at}`);
        all.set(p.key, { value: p.value, at });
        if (CHINESE.test(p.value)) errors.push(`${at}: the English of "${p.key}" contains Chinese`);
        const zh = p.key.replace(/##.*$/s, "");
        const [a, b] = [holesOf(zh), holesOf(p.value)];
        if (a.size !== b.size || [...a].some((n) => !b.has(n))) errors.push(`${at}: the placeholders of "${p.key}" and "${p.value}" differ`);
        const bad = badPlural(p.value) ?? badPlural(zh);
        if (bad || (zh.match(HOLE) ?? []).some((h) => h.includes("|"))) errors.push(`${at}: plural written wrong in "${p.key}" (English only, {name|one|many})`);
      }
    }
    return all;
  };
  const tsKeys = readTables(tables.ts, tsTable);
  const rsKeys = readTables(tables.rs, rsTable);
  const used = { ts: new Set(), rs: new Set() };

  for (const f of files) {
    const kind = f.path.endsWith(".rs") ? "rs" : "ts";
    const table = kind === "rs" ? rsKeys : tsKeys;
    const lines = new Set();
    const problem = (line, text) => errors.push(`${f.path}:${line}: ${text}`);
    const m = markers(f.text, problem);
    const out = {
      problem,
      chinese: (line) => m.ignored.has(line) || lines.add(line),
      use: ({ key, ctx, line, params }) => {
        // `##` separates the context in the tables. The page's t() would show it (tr! in Rust strips it).
        if (kind === "ts" && key.includes("##")) return problem(line, `"${key}": write the context as { ctx: "..." }, not ##`);
        const full = ctx ? `${key}##${ctx}` : key;
        used[kind].add(full);
        const entry = table.get(full);
        // A key without Chinese reads the same in both languages only by accident.
        if (!entry) problem(line, `no English for "${full}"`);
        if (params) {
          const missing = [...holesOf(key)].filter((n) => !params.includes(n));
          if (missing.length) problem(line, `"${key}" is not given {${missing.join("}, {")}}`);
        }
      },
    };
    if (kind === "rs") checkRust(f.text, out);
    else if (f.path.endsWith(".vue")) checkVue(f.text, out, m);
    else if (f.path.endsWith(".css")) f.text.replace(/\/\*[\s\S]*?\*\//g, (c) => c.replace(/[^\n]/g, " ")).split("\n").forEach((l, i) => CHINESE.test(l) && out.chinese(i + 1));
    else checkTs(f.text, out, m);
    if (lines.size) untranslated.set(f.path, [...lines].sort((a, b) => a - b));
  }

  for (const [keys, set] of [[tsKeys, used.ts], [rsKeys, used.rs]]) {
    for (const [key, { at }] of keys) if (!set.has(key)) errors.push(`${at}: "${key}" is not used anywhere`);
  }

  const listed = new Set(pending);
  for (const [file, lines] of untranslated) {
    if (!listed.has(file)) for (const line of lines) errors.push(`${file}:${line}: Chinese text outside t() / <T> / tr!`);
  }
  for (const file of listed) {
    if (!untranslated.has(file)) errors.push(`scripts/i18n-pending.json: ${file} has nothing left to translate (or is gone); remove it from the list`);
  }
  return { errors, untranslated };
}

// ---- the project ----

function walkDir(dir, out = []) {
  if (!existsSync(dir)) return out;
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walkDir(p, out);
    else out.push(p);
  }
  return out;
}

export function projectInput(base = root) {
  const read = (p) => ({ path: path.relative(base, p).split(path.sep).join("/"), text: readFileSync(p, "utf8").replace(/\r\n/g, "\n") }); // Windows checkouts have CRLF
  const all = (dir) => walkDir(path.join(base, dir)).map(read);
  const skip = /^src\/(mock|locales)\/|\.test\.ts$|\.d\.ts$|^core\/src\/i18n\/en\/|(^|\/|_)tests\.rs$/;
  const files = [...all("src").filter((f) => /\.(ts|vue|css)$/.test(f.path)), ...all("electron").filter((f) => f.path.endsWith(".ts")), ...all("core/src").filter((f) => f.path.endsWith(".rs"))].filter((f) => !skip.test(f.path));
  const tables = {
    ts: all("src/locales/en").filter((f) => !/\/(index|merge)\.ts$/.test(f.path)),
    rs: all("core/src/i18n/en").filter((f) => f.path.endsWith(".rs")),
  };
  const pending = JSON.parse(readFileSync(path.join(base, "scripts/i18n-pending.json"), "utf8"));
  return { files, tables, pending };
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const input = projectInput();
  const { errors, untranslated } = check(input);
  const wanted = process.argv.indexOf("--list");
  if (wanted >= 0) {
    for (const [file, lines] of untranslated) {
      if (!file.includes(process.argv[wanted + 1] ?? "")) continue;
      const src = input.files.find((f) => f.path === file).text.split("\n");
      for (const l of lines) console.log(`${file}:${l}: ${src[l - 1].trim()}`);
    }
  }
  if (errors.length) {
    console.error(errors.join("\n"));
    console.error(`check-i18n: ${errors.length} problem(s)`);
    // Not process.exit: that would cut off a long list going into a pipe.
    process.exitCode = 1;
  } else report(untranslated);
}

function report(untranslated) {
  const byDir = new Map();
  for (const [file, lines] of untranslated) {
    const dir = file.split("/").slice(0, -1).slice(0, 3).join("/");
    const d = byDir.get(dir) ?? [0, 0];
    byDir.set(dir, [d[0] + 1, d[1] + lines.length]);
  }
  const total = [...byDir.values()].reduce((a, [f, l]) => [a[0] + f, a[1] + l], [0, 0]);
  console.log(`check-i18n: ok; still to translate: ${total[0]} files, ${total[1]} lines`);
  for (const [dir, [f, l]] of [...byDir].sort()) console.log(`  ${dir}: ${f} files, ${l} lines`);
}
