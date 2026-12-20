// Fails when a global CSS class is the subject of selectors in two or more different files
// (the cause of four "same class name, different style" regressions). Intentional sharing goes
// into scripts/css-shared-classes.json with a one-line reason.
import { readFileSync, readdirSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const allow = JSON.parse(readFileSync(path.join(root, "scripts/css-shared-classes.json"), "utf8"));
const shared = { ...allow.shared, ...allow.known };

function walk(dir, out = []) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, out);
    else out.push(p);
  }
  return out;
}

/** Selector preludes of a stylesheet: [{ selector, line }]; keyframes bodies are skipped. */
function preludes(css, firstLine) {
  const out = [];
  let i = 0;
  let line = firstLine;
  const stack = []; // "rule" | "group" | "skip"
  let start = 0;
  let startLine = line;
  const flush = (end) => {
    const text = css.slice(start, end);
    const lead = text.length - text.trimStart().length;
    const lines = text.slice(0, lead).split("\n").length - 1;
    return { text: text.trim(), line: startLine + lines };
  };
  while (i < css.length) {
    const c = css[i];
    if (c === "/" && css[i + 1] === "*") {
      const end = css.indexOf("*/", i + 2);
      const stop = end < 0 ? css.length : end + 2;
      for (const ch of css.slice(i, stop)) if (ch === "\n") line++;
      i = stop;
      continue;
    }
    if (c === '"' || c === "'") {
      let j = i + 1;
      while (j < css.length && css[j] !== c) j += css[j] === "\\" ? 2 : 1;
      i = j + 1;
      continue;
    }
    if (c === "\n") line++;
    const inDecl = stack.length > 0 && stack[stack.length - 1] !== "group";
    if (c === "{") {
      if (inDecl) {
        stack.push("skip");
      } else {
        const { text, line: l } = flush(i);
        if (text.startsWith("@")) stack.push(/^@(media|supports|layer|container|document)/.test(text) ? "group" : "skip");
        else {
          stack.push("rule");
          out.push({ selector: text, line: l });
        }
      }
      start = i + 1;
      startLine = line;
    } else if (c === "}") {
      stack.pop();
      start = i + 1;
      startLine = line;
    } else if (c === ";" && !inDecl) {
      start = i + 1;
      startLine = line;
    }
    i++;
  }
  return out;
}

/**
 * The classes in the rightmost compound selector of each comma-separated selector, each with its
 * scope: the ancestor part of the selector plus the other classes of the same compound ("" = bare).
 */
function subjects(selector) {
  let s = selector;
  for (let prev = ""; prev !== s; ) {
    prev = s;
    s = s.replace(/:(not|is|where|has|matches)\([^()]*\)/g, "");
  }
  s = s.replace(/\[[^\]]*\]/g, "");
  const parts = [];
  let depth = 0;
  let cur = "";
  for (const ch of s) {
    if (ch === "(") depth++;
    if (ch === ")") depth--;
    if (ch === "," && depth === 0) {
      parts.push(cur);
      cur = "";
    } else cur += ch;
  }
  parts.push(cur);
  const out = [];
  for (const p of parts) {
    const t = p.trim();
    const compound = t.split(/\s*[\s>+~]\s*/).pop() ?? "";
    const ancestors = t.slice(0, t.length - compound.length).trim();
    const names = [...compound.matchAll(/\.(-?[_a-zA-Z][\w-]*)/g)].map((m) => m[1]);
    for (const name of names) {
      const others = names.filter((n) => n !== name).sort().join(".");
      // Pseudo-classes and pseudo-elements do not narrow the scope: `.fr:hover` is still bare.
      out.push({ name, scope: `${ancestors}|${others}`, bare: ancestors === "" && others === "" });
    }
  }
  return out;
}

const detail = process.argv.includes("--detail");
const files = [];
for (const f of walk(path.join(root, "src"))) {
  const rel = path.relative(root, f);
  if (f.endsWith(".css") && rel.startsWith(path.join("src", "styles"))) files.push([rel, readFileSync(f, "utf8"), 1]);
  else if (f.endsWith(".vue")) {
    const text = readFileSync(f, "utf8");
    for (const m of text.matchAll(/<style([^>]*)>([\s\S]*?)<\/style>/g)) {
      if (/\b(scoped|module)\b/.test(m[1])) continue;
      const before = text.slice(0, m.index + m[0].indexOf(">") + 1);
      files.push([rel, m[2], before.split("\n").length]);
    }
  }
}

/** class -> file -> { line, bare, scopes } */
const seen = new Map();
for (const [rel, css, first] of files) {
  for (const { selector, line } of preludes(css, first)) {
    for (const { name, scope, bare } of subjects(selector)) {
      if (!seen.has(name)) seen.set(name, new Map());
      const byFile = seen.get(name);
      if (detail) console.log(`${name}\t${rel}:${line}\t${selector.replace(/\s+/g, " ").slice(0, 100)}`);
      if (!byFile.has(rel)) byFile.set(rel, { line, bare: false, scopes: new Set(), bareLine: 0 });
      const e = byFile.get(rel);
      e.scopes.add(scope);
      if (bare && !e.bare) {
        e.bare = true;
        e.bareLine = line;
      }
    }
  }
}

/**
 * A collision: bare rules (no ancestor, no sibling class) for the class in two files, or the same
 * scope in two files. A bare rule in one file plus context overrides (`.pod .btn`) elsewhere is the
 * normal component-plus-override pattern and is not reported.
 */
function collides(byFile) {
  if (byFile.size < 2) return false;
  const entries = [...byFile.values()];
  if (entries.filter((e) => e.bare).length > 1) return true;
  const count = new Map();
  for (const e of entries) for (const sc of e.scopes) count.set(sc, (count.get(sc) ?? 0) + 1);
  return [...count.values()].some((n) => n > 1);
}

let bad = 0;
for (const [name, byFile] of [...seen].sort((a, b) => a[0].localeCompare(b[0]))) {
  if (name in shared || !collides(byFile)) continue;
  bad++;
  console.error(`.${name} is styled in ${byFile.size} files:`);
  for (const [file, e] of byFile) console.error(`  ${file}:${e.bare ? e.bareLine : e.line}${e.bare ? " (bare)" : ""}`);
}
const stale = Object.keys(allow.shared ?? {}).filter((n) => !collides(seen.get(n) ?? new Map()));
for (const n of stale) console.error(`note: ".${n}" is in css-shared-classes.json but no longer collides`);
if (bad) {
  console.error(`\n${bad} class name(s) collide. Rename one side, or list it in scripts/css-shared-classes.json with a reason.`);
  process.exit(1);
}
console.log(`CSS classes ok (${seen.size} classes, ${files.length} stylesheets, ${Object.keys(allow.known ?? {}).length} known collisions pending a fix)`);
