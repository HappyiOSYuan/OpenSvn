/** The demo `hooks/` directory and the settings forms of the nine hooks. */
import type {
  CommandError,
  HookCheck,
  HookConfig,
  HookContent,
  HookEntry,
  HookFiles,
  HookForm,
  HookFormChanged,
  HookForms,
  HookName,
  HookTryInput,
  PreCommitCfg,
  HookTryResult,
  HookTryStep,
} from "../api/types";
import { inPeriods, under } from "../utils/hookForm";
import { FORM_DEFAULTS, formScript, groups, noRule, presets, records, scriptOf, users } from "./hookForms";

const STANDARD = ["start-commit", "pre-commit", "post-commit", "pre-revprop-change", "post-revprop-change", "pre-lock", "post-lock", "pre-unlock", "post-unlock"];
const RULES_SH = "opensvn-commit-rules.sh";

interface File {
  content: string;
  /** Written by OpenSvn. */
  ours?: boolean;
}

const lockScript = `#!/bin/sh
# 锁定前检查：二进制素材只能由设计组加锁
REPOS="$1"
LOCK_PATH="$2"
USER="$3"
case "$LOCK_PATH" in
  *.psd|*.sketch)
    if ! grep -qx "$USER" "$REPOS/conf/designers"; then
      echo "只有设计组可以锁定 $LOCK_PATH" >&2
      exit 1
    fi
    ;;
esac
exit 0
`;
const longLine = `EXCLUDE="${Array.from({ length: 30 }, (_, i) => `module-${i}/target`).join(" ")}"`;
const bigScript = ["#!/bin/bash", "# 同步到异地镜像", longLine, ...Array.from({ length: 596 }, (_, i) => `echo "step ${i + 1}" >> "$LOG"`), "exit 0", ""].join("\n");

const files = new Map<string, File>([
  ["pre-commit", { content: "#!/bin/sh\n# 原来的提交检查：trunk 上不允许提交 .orig 文件\n\"$SVNLOOK\" changed -t \"$2\" \"$1\" | grep -q '\\.orig$' && exit 1\nexit 0\n" }],
  ["pre-lock", { content: lockScript }],
  ["sync-mirror.sh", { content: bigScript }],
  ["notify.py", { content: "#!/usr/bin/env python3\nimport sys\nprint(sys.argv[1:])\n" }],
  ["commit-email-notification-for-settlement.conf", { content: "to = dev@example.com\n" }],
  ["pre-lock.bak-20261221-183000", { content: lockScript.replace("*.psd|*.sketch", "*.psd") }],
  ...STANDARD.map((h): [string, File] => [`${h}.tmpl`, { content: `#!/bin/sh\n# ${h} 示例（SVN 自带）\nREPOS="$1"\nexit 0\n` }]),
]);

/** The samples that fail when switched on as they are. */
const BROKEN = ["start-commit", "pre-commit", "post-commit", "post-revprop-change", "post-lock", "post-unlock"];
/** Scenarios where every one of them was created from the sample, and the merge of two checks left the pre-commit one behind OpenSvn's. */
const sampleScenario = (s: string) => s === "srv-hook-sample" || s.startsWith("ci-rej-fault");
let seeded = false;
function seed(scenario: string) {
  if (seeded || !sampleScenario(scenario)) return;
  seeded = true;
  for (const h of BROKEN) files.set(h, { content: files.get(`${h}.tmpl`)!.content });
}
const sampleOf = (name: string) => {
  const hook = name.replace(/\.disabled$/, "").replace(/\.local$/, "");
  const content = files.get(name)?.content;
  return BROKEN.includes(hook) && !name.endsWith(".tmpl") && content !== undefined && content === files.get(`${hook}.tmpl`)?.content;
};

/** The settings OpenSvn wrote, by hook. */
const cfgs: Record<string, any> = {};
let conflicted = false;
let refused = false;
const saved = new Map<string, number>();

const sha = (s: string) => {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (Math.imul(h, 31) + s.charCodeAt(i)) | 0;
  return `sha-${s.length}-${h >>> 0}`;
};

/** Enough of `sh -n` for the demo: `if` / `fi` must pair up. */
function check(content: string): HookCheck {
  const first = content.split("\n")[0] ?? "";
  if (!/^#!.*\b(sh|bash)\b/.test(first)) return { checkable: false, ok: true, reason: first.startsWith("#!") ? "只能检查 sh 和 bash 脚本" : "第一行没有 #!，不知道用什么解释器", errors: [], warnings: [] };
  const lines = content.split("\n");
  let depth = 0;
  let bad = 0;
  lines.forEach((l, i) => {
    if (/^\s*if\b/.test(l)) depth++;
    if (/^\s*fi\b/.test(l) && --depth < 0 && !bad) bad = i + 1;
  });
  if (!bad && depth > 0) bad = lines.length;
  if (!bad) return { checkable: true, ok: true, reason: null, errors: [], warnings: [] };
  return { checkable: true, ok: false, reason: null, errors: [{ line: bad, message: `/bin/sh: line ${bad}: syntax error near unexpected token \`fi'`, source: lines[bad - 1] ?? "" }], warnings: [] };
}

function diff(a: string, b: string): string {
  const x = a.split("\n");
  const y = b.split("\n");
  let s = 0;
  while (s < x.length && s < y.length && x[s] === y[s]) s++;
  let e = 0;
  while (e < x.length - s && e < y.length - s && x[x.length - 1 - e] === y[y.length - 1 - e]) e++;
  if (s === x.length && s === y.length) return "";
  const from = Math.max(0, s - 3);
  const out = ["--- a", "+++ b", `@@ -${from + 1} +${from + 1} @@`, ...x.slice(from, s).map((l) => ` ${l}`), ...x.slice(s, x.length - e).map((l) => `-${l}`), ...y.slice(s, y.length - e).map((l) => `+${l}`), ...x.slice(x.length - e, x.length - e + 3).map((l) => ` ${l}`)];
  return out.join("\n") + "\n";
}

function backup(name: string) {
  const f = files.get(name);
  if (!f) return null;
  const n = (saved.get(name) ?? 0) + 1;
  saved.set(name, n);
  const id = `${name}.bak-20261221-1900${String(n).padStart(2, "0")}`;
  files.set(id, { content: f.content });
  return id;
}

export interface HookEnv {
  scenario: string;
  /** The merge check is installed (its files then exist). */
  guard: () => boolean;
  guardConfig: () => HookConfig | null;
  err: (kind: CommandError["kind"], message: string) => CommandError;
}

function entry(name: string, env: HookEnv): HookEntry {
  const f = files.get(name);
  const stem = name.replace(/\.disabled$/, "");
  const standard = STANDARD.includes(name);
  const kind: HookEntry["kind"] = name.includes(".bak-") ? "backup" : name.endsWith(".tmpl") ? "template" : name.startsWith("opensvn-") ? "opensvn" : standard ? "standard" : name.endsWith(".local") ? "original" : "other";
  const hook = standard ? name : name.endsWith(".local") ? name : STANDARD.includes(stem) && name.endsWith(".disabled") ? stem : null;
  return {
    name,
    hook,
    kind,
    exists: !!f || env.guard(),
    size: f?.content.length ?? 120,
    modified: 1797910607,
    enabled: standard || kind === "original",
    disabled: name.endsWith(".disabled"),
    executable: true,
    text: true,
    editable: kind !== "backup",
    deletable: !standard && kind !== "opensvn",
    symlink: false,
    opensvn: !!f?.ours || name.startsWith("opensvn-"),
    sample: sampleOf(name),
  };
}

function guardFiles(env: HookEnv) {
  return env.guard() ? ["opensvn-merge-guard.sh", "opensvn-merge-guard.conf"] : [];
}

function list(env: HookEnv): HookFiles {
  const names = [...files.keys(), ...guardFiles(env)];
  const out = names.map((n) => entry(n, env));
  for (const h of STANDARD) {
    if (!files.has(h)) out.push({ ...entry(h, env), exists: false, enabled: false, size: null, modified: null, executable: null, opensvn: false });
  }
  return { platform: "unix", hooks_dir: "/Users/linzhiyuan/SvnRepos/team-docs/hooks", files: out };
}

const chain = (marker: string): File => ({ content: `#!/bin/sh\n# ${marker}\n# 由 OpenSvn 改写：按顺序运行下面的检查\nexit 0\n`, ours: true });

/** Keep the repository's own hook as `<name>.local`. */
function moveAside(name: string) {
  const f = files.get(name);
  if (f && !f.ours) files.set(`${name}.local`, f);
}
function removeChain(name: string) {
  const local = files.get(`${name}.local`);
  files.delete(`${name}.local`);
  if (local) files.set(name, local);
  else files.delete(name);
  files.delete(`${name}.disabled`);
}

function writeForm(hook: string, config: any) {
  cfgs[hook] = structuredClone(config);
  for (const n of [...unreadable]) if (n === `opensvn-${hook}.conf` || (hook === "pre-commit" && /merge-guard|dir-rules/.test(n))) unreadable.delete(n);
  for (const [name, content] of scriptOf(hook, config)) files.set(name, { content, ours: true });
  moveAside(hook);
  files.set(hook, chain(`OPENSVN-${hook.toUpperCase()}-CHAIN`));
  files.delete(`${hook}.disabled`);
}
function removeForm(hook: string) {
  for (const [name] of scriptOf(hook, cfgs[hook])) files.delete(name);
  if (hook === "pre-commit") files.delete(RULES_SH);
  delete cfgs[hook];
  removeChain(hook);
}
const modifiedOf = (hook: string) =>
  scriptOf(hook, cfgs[hook])
    .filter(([name]) => files.has(name) && files.get(name)!.content !== formScript(name))
    .map(([name]) => name);

function formOf(hook: HookName, env: HookEnv): HookForm {
  const out: HookForm = { hook, state: "none", config: null, defaults: structuredClone(FORM_DEFAULTS[hook]), local_script: null, modified: [], error: null, permission_issues: [], last_notify: null };
  const guard = hook === "pre-commit" ? env.guardConfig() : null;
  const active = !!files.get(hook)?.ours || (!!guard && !files.has(`${hook}.disabled`));
  const off = !!files.get(`${hook}.disabled`)?.ours;
  const broken = (name: string) => {
    const e = check(files.get(name)?.content ?? "#!/bin/sh").errors[0];
    return e ? { file: name, line: e.line, message: e.message } : null;
  };
  if (active || off) {
    const config = cfgs[hook] ?? (guard ? structuredClone(FORM_DEFAULTS["pre-commit"]) : null);
    if (config && hook === "pre-commit") config.guard = guard;
    out.config = structuredClone(config);
    const lost = [...unreadable].filter((n) => (hook === "pre-commit" ? n === "opensvn-merge-guard.conf" || n === "opensvn-dir-rules.conf" : n === `opensvn-${hook}.conf`));
    // What cannot be read has its default.
    if (lost.includes("opensvn-dir-rules.conf")) (out.config as PreCommitCfg).dirs = [];
    else if (lost.length && hook !== "pre-commit") out.config = structuredClone(FORM_DEFAULTS[hook]);
    out.modified = [...modifiedOf(hook), ...lost];
    out.local_script = files.has(`${hook}.local`) ? `${hook}.local` : null;
    if (hook.startsWith("post-")) out.last_notify = presets.notify(env.scenario, hook);
  }
  if (active) {
    out.error = out.local_script ? broken(out.local_script) : null;
    out.state = out.error ? "error" : out.modified.length || !out.config ? "manual" : noRule(hook, out.config) ? "no_rule" : "active";
  } else if (off) out.state = "disabled";
  else if (files.has(hook)) {
    if (sampleOf(hook)) out.state = "sample";
    else {
      out.error = broken(hook);
      out.state = out.error ? "error" : "custom";
    }
  } else if (files.has(`${hook}.disabled`)) out.state = "disabled";
  return out;
}

function forms(env: HookEnv): HookForms {
  const bare = env.scenario === "srv-hooks-new";
  return {
    platform: "unix",
    hooks: (STANDARD as HookName[]).map((h) => formOf(h, env)),
    users: bare ? [] : users,
    groups: bare ? [] : groups,
    accounts_error: null,
    server_time: "2026-12-23T14:35:00+08:00",
  };
}

// ---- 试一下 ----
const listed = (list: string[], user: string) => list.some((p) => (p.startsWith("@") ? groups.find((g) => g.name === p.slice(1))?.members.includes(user) : p === user));

function tryOp(input: HookTryInput, env: HookEnv): HookTryResult {
  const steps: HookTryStep[] = [];
  let stopped: ["refuse" | "error", string, string] | null = null;
  const step = (hook: string, script: string, result: HookTryStep["result"], note: string | null = null, rule: string | null = null) => steps.push({ hook, script, result, note, rule });
  const stop = (hook: string, script: string, result: "refuse" | "error", said: string, rule: string | null = null) => {
    stopped = [result, hook, said];
    step(hook, script, result, null, rule);
  };
  const hooks: HookName[] = input.op === "commit" ? ["start-commit", "pre-commit"] : input.op === "revprop" ? ["pre-revprop-change"] : input.op === "lock" ? ["pre-lock"] : ["pre-unlock"];
  for (const hook of hooks) {
    const f = formOf(hook, env);
    const script = hook === "pre-commit" ? "opensvn-dir-rules.sh" : `opensvn-${hook}.sh`;
    if (stopped) step(hook, hook, "skipped", "前面已经拒绝");
    else if (f.state === "none") step(hook, hook, "none");
    else if (f.state === "disabled") step(hook, hook, "skipped", "钩子已停用");
    else if (f.state === "custom") step(hook, hook, "unknown", "这是自己写的脚本，试运行不运行它");
    else if (f.state === "sample") step(hook, hook, "unknown", "这是原样的 SVN 示例脚本，试运行不运行它");
    else if (f.state === "error") stop(hook, f.error!.file, "error", f.error!.message);
    else if (f.state === "manual") step(hook, script, "unknown", "脚本被手工改过，这里不运行它");
    else {
      const c = f.config as any;
      const allowed = (list: string[]) => listed(list, input.user);
      const outside = (r: any) => inPeriods(r.periods, input.day, input.time) && !allowed(r.allowed) && !allowed(r.exceptions);
      if (hook === "start-commit") outside(c) ? stop(hook, script, "refuse", c.message) : step(hook, script, "pass");
      else if (hook === "pre-commit") {
        if (c.guard) step(hook, "opensvn-merge-guard.sh", "unknown", "合并检查要有真实的提交内容，试运行不检查");
        if (Object.values(c.rules).some((r: any) => r.enabled)) step(hook, RULES_SH, "unknown", "提交规则要有真实的提交内容，试运行不检查");
        if (c.dirs.length) {
          const hit = c.dirs.find((r: any) => r.enabled && outside(r) && input.paths.some((p) => under(p, r.path, r.recursive)));
          hit ? stop(hook, script, "refuse", hit.message, hit.name) : step(hook, script, "pass");
        }
      } else if (hook === "pre-revprop-change") {
        const own = c.mode !== "listed" && input.user === "zhou.mh";
        own || (c.mode !== "own" && allowed(c.allowed)) ? step(hook, script, "pass") : stop(hook, script, "refuse", c.message);
      } else if (hook === "pre-lock") {
        const file = input.paths.map((p) => (p.startsWith("/") ? p : `/${p}`)).every((p) => (!c.paths.length || c.paths.some((d: string) => under(p, d, true))) && (!c.extensions.length || c.extensions.some((e: string) => p.toLowerCase().endsWith(`.${e}`))));
        const ok = (!c.allowed.length || allowed(c.allowed)) && file && !(input.steal && c.forbid_steal && !allowed(c.steal_exceptions));
        ok ? step(hook, script, "pass") : stop(hook, script, "refuse", c.message);
      } else {
        c.restrict && input.steal !== false && !allowed(c.allowed) ? stop(hook, script, "refuse", c.message) : step(hook, script, "pass");
      }
    }
    if (f.local_script && f.state !== "error") step(hook, f.local_script, stopped ? "skipped" : "unknown", stopped ? "前面已经拒绝" : "试运行不运行原有脚本");
  }
  if (input.op === "revprop" && steps.every((s) => s.result === "none" || s.result === "skipped"))
    return { verdict: "refuse", output: "svn: E165006: Repository has not been enabled to accept revision propchanges;\nask the administrator to create a pre-revprop-change hook\n", steps };
  const s = stopped as ["refuse" | "error", string, string] | null;
  if (!s) return { verdict: steps.some((x) => x.result === "unknown") ? "unknown" : "pass", output: "", steps };
  const [verdict, hook, said] = s;
  const what = hook === "pre-revprop-change" ? "Revprop change" : hook === "pre-lock" ? "Lock" : hook === "pre-unlock" ? "Unlock" : "Commit";
  const head = hook === "pre-lock" || hook === "pre-unlock" ? "svn: warning: W165001" : "svn: E165001";
  return { verdict, output: `${head}: ${what} blocked by ${hook} hook (exit code 1) with output:\n${said}\n`, steps };
}

function seedForms(scenario: string) {
  const preset = presets.of(scenario);
  if (!preset || seededForms) return;
  seededForms = true;
  for (const h of preset.remove) files.delete(h);
  for (const [name, content] of preset.files) files.set(name, { content });
  for (const [hook, config] of preset.forms) writeForm(hook, config);
  for (const hook of preset.off) {
    files.set(`${hook}.disabled`, files.get(hook)!);
    files.delete(hook);
  }
  for (const name of preset.edited) files.get(name)!.content += "# 手工改过\n";
  for (const name of preset.unreadable ?? []) unreadable.add(name);
}
let seededForms = false;
const unreadable = new Set<string>();

/** As the backend reports it: a switched-off pre-commit is not "installed". */
export const preCommitOff = () => files.has("pre-commit.disabled");

export function hookMock(cmd: string, a: Record<string, any>, env: HookEnv): unknown {
  const name: string = a.name;
  seed(env.scenario);
  seedForms(env.scenario);
  const f = files.get(name);
  switch (cmd) {
    case "hook_default_script":
      return `#!/bin/sh\n# ${a.hook} 钩子：OpenSvn 写的默认脚本，直接放行。\nexit 0\n`;
    case "server_hook_locate":
      return env.scenario === "ci-rej-fault" ? "team-docs" : null;
    case "hook_use_defaults": {
      const replaced = [...files.keys()].filter((n) => sampleOf(n) && !n.endsWith(".disabled"));
      for (const n of replaced) {
        backup(n);
        files.set(n, { content: "#!/bin/sh\n# OpenSvn 写的默认脚本，直接放行。\nexit 0\n" });
      }
      return { replaced, failed: [], files: list(env) };
    }
    case "hook_files":
      return list(env);
    case "hook_file_read": {
      const content = f?.content ?? (guardFiles(env).includes(name) ? `#!/bin/sh\n# 由 OpenSvn 生成：只允许管理员合并\nexit 0\n` : null);
      return { name, exists: content !== null, content: content ?? "", sha256: content === null ? null : sha(content), size: content?.length ?? 0, editable: !name.includes(".bak-"), reason: name.includes(".bak-") ? "备份文件只能查看和恢复" : null, newline: "lf", bom: false } satisfies HookContent;
    }
    case "hook_file_check":
      return check(a.content);
    case "hook_file_preview": {
      const old = f?.content ?? "";
      return { name, exists: !!f, base_sha256: f ? sha(f.content) : null, changed: old !== a.content, diff: diff(old, a.content), check: check(a.content) };
    }
    case "hook_file_save": {
      if (env.scenario === "srv-hook-conflict" && !conflicted && f) {
        conflicted = true;
        f.content = `${f.content}# 别人加的一行\n`;
      }
      if ((f ? sha(f.content) : null) !== a.baseSha256) throw env.err("authz_changed", `${name} 在打开之后被别人改过了，请重新打开再改。`);
      const c = check(a.content);
      if (!c.ok) return { saved: false, check: c, sha256: null, backup: null };
      const made = backup(name);
      files.set(name, { content: a.content, ours: f?.ours });
      return { saved: true, check: c, sha256: sha(a.content), backup: made };
    }
    case "hook_file_backups":
      return [...files.keys()]
        .filter((n) => n.startsWith(`${name}.bak-`))
        .sort()
        .reverse()
        .map((id) => ({ id, size: files.get(id)!.content.length, created: id.slice(name.length + 5) }));
    case "hook_file_restore": {
      const source = files.get(a.id);
      if (!source) throw env.err("not_found", `没有这个备份：${a.id}`);
      const content = source.content;
      backup(name);
      files.set(name, { content, ours: f?.ours });
      return { name, exists: true, content, sha256: sha(content), size: content.length, editable: true, reason: null, newline: "lf", bom: false };
    }
    case "hook_disable":
    case "hook_enable": {
      const [from, to] = cmd === "hook_disable" ? [name, `${name}.disabled`] : [`${name}.disabled`, name];
      const file = files.get(from);
      if (!file) throw env.err("not_found", `没有钩子 ${name}`);
      files.delete(from);
      files.set(to, file);
      return list(env);
    }
    case "hook_forms_get":
      return forms(env);
    case "hook_form_save":
    case "hook_form_remove": {
      const hook = a.hook as HookName;
      const act = (): HookFormChanged => {
        if (env.scenario === "srv-hooks-applyfail" && !refused) {
          refused = true;
          throw env.err("other", "写不进 hooks/pre-commit：Permission denied");
        }
        const edited = modifiedOf(hook);
        if (edited.length && !a.confirmOverwrite) return { saved: false, needs_confirm: true, modified: edited, forms: forms(env) };
        for (const n of edited) backup(n);
        // What was asked for, for the UI tests to look at.
        if (cmd === "hook_form_save") ((window as any).__hookSaves ??= []).push(structuredClone(a.config));
        if (cmd === "hook_form_save") writeForm(hook, a.config);
        else removeForm(hook);
        return { saved: true, needs_confirm: false, modified: edited, forms: forms(env) };
      };
      return env.scenario === "srv-hooks-slow" ? new Promise((done) => setTimeout(() => done(act()), 2500)) : act();
    }
    case "hook_try":
      return tryOp(a as unknown as HookTryInput, env);
    case "hook_notify_test":
      return /fail|down/.test(a.url) ? { ok: false, error: "连不上通知地址（curl 退出码 7）" } : { ok: true, error: null };
    case "hook_log_read": {
      const lines = records(env.scenario, a.hook);
      return { lines: lines.slice(0, a.limit), truncated: lines.length > a.limit, path: `/Users/linzhiyuan/SvnRepos/team-docs/opensvn-logs/${a.hook}.log` };
    }
    default:
      return undefined;
  }
}
