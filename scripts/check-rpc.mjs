// Keeps the three lists of backend methods in step: what the page calls (src/api), what
// electron/main.ts lets through (METHODS), and what opensvn-core answers (core/src dispatchers).
// A new RPC that is missing from METHODS works in `dev:mock` and fails in the packaged app
// with "unknown method".
import { readFileSync, readdirSync, existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const read = (p) => readFileSync(path.join(root, p), "utf8");
const allow = JSON.parse(read("scripts/rpc-allow.json"));
const problems = [];
const lineOf = (text, index) => text.slice(0, index).split("\n").length;

function walk(dir, out = []) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) walk(p, out);
    else out.push(p);
  }
  return out;
}

// 1. What the page calls: `call<T>("name"` / `invoke<T>("name"` in src (the mock answers them, it does not call them).
const frontend = new Map(); // name -> "file:line"
for (const f of walk(path.join(root, "src"))) {
  if (!/\.(ts|vue)$/.test(f) || f.includes(`${path.sep}mock${path.sep}`)) continue;
  const rel = path.relative(root, f);
  const text = readFileSync(f, "utf8");
  for (const m of text.matchAll(/\b(?:call|invoke)\s*(?:<[^()]*?>)?\s*\(\s*(["'`])([A-Za-z_0-9]+)\1/g)) {
    if (!frontend.has(m[2])) frontend.set(m[2], `${rel}:${lineOf(text, m.index)}`);
  }
  text.split("\n").forEach((rawLine, i) => {
    const code = rawLine.replace(/\/\/.*$/, "");
    if (/^\s*(\*|\/\*)/.test(rawLine)) return;
    for (const m of code.matchAll(/(?<![\w.])(?:call|invoke)\s*(?:<[^()]*?>)?\s*\(\s*([A-Za-z_][\w.]*)/g)) {
      if (/\b(async\s+)?function\s+(call|invoke)\b/.test(code) || /^(cmd|method)$/.test(m[1])) continue;
      problems.push(`${rel}:${i + 1}: ${m[0].trim()} -- the method name is not a string literal, so it cannot be checked; use a literal`);
    }
  });
}

// 2. electron/main.ts METHODS.
const mainTs = read("electron/main.ts");
const block = mainTs.match(/const METHODS = new Set\(\[([\s\S]*?)\]\);/);
if (!block) throw new Error("METHODS not found in electron/main.ts");
const methods = new Set([...block[1].matchAll(/"([A-Za-z_0-9]+)"/g)].map((m) => m[1]));

// 3. What the core answers: match arms of the dispatchers.
const dispatchers = ["core/src/rpc.rs", "core/src/access/cmds.rs", "core/src/repo_cmds.rs", "core/src/extras/cmds.rs", "core/src/server/api.rs"];
const core = new Set();
for (const f of dispatchers) {
  for (const m of read(f).matchAll(/^\s*((?:"[a-z_0-9]+"\s*\|\s*)*"[a-z_0-9]+")\s*(?:if [^=]*)?=>/gm)) {
    for (const n of m[1].matchAll(/"([a-z_0-9]+)"/g)) core.add(n[1]);
  }
}
const writeBlock = read("core/src/rpc.rs").match(/const WRITE_METHODS: \[&str; (\d+)\] = \[([\s\S]*?)\];/);
if (!writeBlock) throw new Error("WRITE_METHODS not found in core/src/rpc.rs");
const writes = [...writeBlock[2].matchAll(/"([a-z_0-9]+)"/g)].map((m) => m[1]);
if (Number(writeBlock[1]) !== writes.length) problems.push(`core/src/rpc.rs: WRITE_METHODS declares ${writeBlock[1]} entries but lists ${writes.length}`);

const mockOnly = new Set(allow.mockOnly ?? []);
for (const [name, where] of frontend) {
  if (!methods.has(name) && !mockOnly.has(name)) problems.push(`${where}: "${name}" is called by the page but missing from METHODS in electron/main.ts (packaged app: "unknown method")`);
  else if (!core.has(name) && !mockOnly.has(name)) problems.push(`${where}: "${name}" is called by the page but the core has no such method`);
}
for (const name of methods) if (!core.has(name)) problems.push(`electron/main.ts: METHODS lists "${name}" but the core has no such method`);
for (const name of writes) {
  if (!core.has(name)) problems.push(`core/src/rpc.rs: WRITE_METHODS lists "${name}" but no dispatcher answers it`);
  if (!methods.has(name)) problems.push(`core/src/rpc.rs: WRITE_METHODS lists "${name}" but it is missing from METHODS (unreachable)`);
}
// A method that looks like it changes the working copy but is not in WRITE_METHODS skips the per-working-copy lock.
const readOnly = /(precheck|preview|eligible|options|_check|_info|preflight)/;
const looksWrite = /^(svn_)?(revert|add|cleanup|delete|resolve|update|commit|switch|merge|move|copy|lock|unlock|ignore|unignore|relocate|upgrade|prop_set|prop_delete|patch_apply|patch_undo|set_depth|fix_rename|file_op_undo|restore|stash_save|stash_apply|changelist_(add|remove|rename|delete)|snapshot_(restore|undo)|branch_create|merge_undo|switch_undo)/;
const notWrites = allow.notWorkingCopyWrite ?? {};
for (const name of methods) {
  if (looksWrite.test(name) && !readOnly.test(name) && !writes.includes(name) && !(name in notWrites)) {
    problems.push(`"${name}" looks like a working-copy write but is not in WRITE_METHODS; add it there, or to notWorkingCopyWrite in scripts/rpc-allow.json with a reason`);
  }
}
for (const name of Object.keys(notWrites)) if (writes.includes(name)) problems.push(`scripts/rpc-allow.json: "${name}" is in WRITE_METHODS, remove it from notWorkingCopyWrite`);

if (problems.length) {
  for (const p of problems) console.error(p);
  console.error(`\n${problems.length} problem(s) in the RPC lists.`);
  process.exit(1);
}
console.log(`RPC lists ok (${frontend.size} called by the page, ${methods.size} in METHODS, ${core.size} in the core, ${writes.length} write methods)`);
