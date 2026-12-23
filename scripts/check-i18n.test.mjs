// Good and bad samples for check-i18n.mjs (node --test).
import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";
import { test } from "node:test";
import { check, projectInput } from "./check-i18n.mjs";

const table = (pairs) => [{ path: "src/locales/en/a.ts", text: `const table = { ${pairs} };\nexport default table;\n` }];
const rsTable = (pairs) => [{ path: "core/src/i18n/en/a.rs", text: `pub const TABLE: &[(&str, &str)] = &[${pairs}];\n` }];
const run = (path, text, { ts = "", rs = "", pending = [] } = {}) => check({ files: [{ path, text }], tables: { ts: ts ? table(ts) : [], rs: rs ? rsTable(rs) : [] }, pending }).errors;
const has = (errors, part) => assert.ok(errors.some((e) => e.includes(part)), `${part} not in ${JSON.stringify(errors)}`);
const IMPORT = 'import { t } from "../i18n";\n';

test("wrapped TypeScript with matching English passes", () => {
  assert.deepEqual(run("src/a.ts", `${IMPORT}export const f = (n) => t("{n} 个文件", { n }) + t("关", { ctx: "switch" });`, { ts: '"{n} 个文件": "{n} {n|file|files}", "关##switch": "Off"' }), []);
});

test("Chinese outside t() is reported in scripts and templates", () => {
  has(run("src/a.ts", 'export const a = "中文";'), "Chinese text outside");
  has(run("src/a.ts", "export const a = (n) => `第 ${n} 个`;"), "Chinese text outside");
  has(run("src/A.vue", "<template><p>中文</p></template>"), "Chinese text outside");
  has(run("src/A.vue", '<template><p title="中文" /></template>'), "Chinese text outside");
  has(run("src/A.vue", "<template><p :title=\"x ? '中文' : ''\" /></template>"), "Chinese text outside");
});

test("comments and marked lines are not text to translate", () => {
  assert.deepEqual(run("src/a.ts", '// 注释\nexport const a = 1; /* 注释 */\n// i18n-ignore: a name\nexport const b = "中文";'), []);
  assert.deepEqual(run("src/A.vue", "<template><!-- 注释 --><p /></template>"), []);
  has(run("src/a.ts", 'export const b = "中文"; // i18n-ignore'), "needs");
});

test("table mistakes are reported", () => {
  const use = `${IMPORT}export const f = (n) => t("{n} 个", { n });`;
  has(run("src/a.ts", use), "no English");
  has(run("src/a.ts", use, { ts: '"{n} 个": "{count}"' }), "placeholders");
  has(run("src/a.ts", use, { ts: '"{n} 个": "{n} 个"' }), "contains Chinese");
  has(run("src/a.ts", use, { ts: '"{n} 个": "{n} {n|file}"' }), "plural");
  has(run("src/a.ts", "export const a = 1;", { ts: '"多余": "Extra"' }), "not used");
});

test("## written inside the text is an error", () => {
  has(run("src/a.ts", `${IMPORT}export const f = () => t("关##switch");`, { ts: '"关##switch": "Off"' }), "not ##");
  has(run("src/A.vue", '<template><T k="关##switch" /></template>', { ts: '"关##switch": "Off"' }), "not ##");
  // Rust writes its context this way: tr! takes the suffix off.
  assert.deepEqual(run("core/src/a.rs", 'fn f() -> String { tr!("关##switch") }', { rs: '("关##switch", "Off")' }), []);
});

test("t() at the top level and with a variable key are errors", () => {
  has(run("src/a.ts", `${IMPORT}export const A = t("好");`, { ts: '"好": "Good"' }), "top level");
  has(run("src/a.ts", `${IMPORT}export const f = (k) => t(k);`), "string literal");
  assert.deepEqual(run("src/a.ts", `${IMPORT}// i18n-keys: "好"\nexport const f = (k) => t(k);`, { ts: '"好": "Good"' }), []);
});

test("<T> takes its key and slots", () => {
  assert.deepEqual(run("src/A.vue", '<template><T k="把 {app} 拖进去"><template #app><b /></template></T></template>', { ts: '"把 {app} 拖进去": "Drag {app} in"' }), []);
});

test("Rust: tr! passes, other strings are reported, tests are skipped", () => {
  assert.deepEqual(run("core/src/a.rs", 'fn f(p: u16) -> String { tr!("端口 {port}", port = p) }\n#[cfg(test)]\nmod tests { fn g() { "中文"; } }', { rs: '("端口 {port}", "Port {port}")' }), []);
  has(run("core/src/a.rs", 'fn f() -> &\'static str { "中文" }'), "Chinese text outside");
});

test("the pending list hides a file, and must be trimmed once it is clean", () => {
  assert.deepEqual(run("src/a.ts", 'export const a = "中文";', { pending: ["src/a.ts"] }), []);
  has(run("src/a.ts", "export const a = 1;", { pending: ["src/a.ts"] }), "remove it from the list");
});

test("a Windows checkout (CRLF) gives the same result", () => {
  const base = mkdtempSync(path.join(tmpdir(), "i18n-crlf-"));
  try {
    const put = (p, text) => {
      mkdirSync(path.dirname(path.join(base, p)), { recursive: true });
      writeFileSync(path.join(base, p), text.replace(/\n/g, "\r\n"));
    };
    put("src/locales/en/a.ts", "const table = {};\nexport default table;\n");
    put("src/a.ts", '// i18n-ignore: a name\nexport const b = "中文";\n');
    put("electron/a.ts", "export const a = 1;\n");
    put("core/src/a.rs", 'fn f() -> String { tr!("第一行。\\\n    第二行") }\n');
    put("core/src/i18n/en/a.rs", 'pub const TABLE: &[(&str, &str)] = &[("第一行。第二行", "One. Two")];\n');
    put("scripts/i18n-pending.json", "[]\n");
    assert.deepEqual(check(projectInput(base)).errors, []);
  } finally {
    rmSync(base, { recursive: true, force: true });
  }
});
