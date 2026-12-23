/** The demo `hooks/` directory, commit rules and post-commit message. */
import type {
  CommandError,
  HookCheck,
  HookContent,
  HookEntry,
  HookFiles,
  HookMessageConfig,
  HookMessageStatus,
  HookRulesConfig,
  HookRulesStatus,
} from "../api/types";

const STANDARD = ["start-commit", "pre-commit", "post-commit", "pre-revprop-change", "post-revprop-change", "pre-lock", "post-lock", "pre-unlock", "post-unlock"];
const RULES_SH = "opensvn-commit-rules.sh";
const RULES_CONF = "opensvn-commit-rules.conf";
const MSG_SH = "opensvn-post-message.sh";
const MSG_CONF = "opensvn-post-message.conf";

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

let rules: HookRulesConfig | null = null;
let message: HookMessageConfig | null = null;
let conflicted = false;
const saved = new Map<string, number>();

const defaults: HookRulesConfig = {
  require_message: { enabled: false, min_chars: 5, message: "请写提交说明（至少 5 个字）。" },
  ticket: { enabled: false, format: "{KEY}-{n}", regex: false, message: "提交说明里要写单号，例如 PROJ-123。" },
  max_file_size: { enabled: false, max_bytes: 10 * 1024 * 1024, message: "有文件超过大小上限，不能提交：" },
  forbidden_extensions: { enabled: false, extensions: [], message: "这些类型的文件不能提交：" },
};

const rulesScript = "#!/bin/sh\n# OPENSVN-COMMIT-RULES\n# pre-commit check: message, ticket number, file size, file types.\nREPOS=\"$1\"\nTXN=\"$2\"\nexit 0\n";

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

function modifiedRules(): string[] {
  const f = files.get(RULES_SH);
  return f && f.content !== rulesScript ? [RULES_SH] : [];
}
function rulesStatus(): HookRulesStatus {
  const present = !!rules && files.has(RULES_SH);
  return {
    platform: "unix",
    installed: present && !!files.get("pre-commit")?.ours,
    disabled: present && files.has("pre-commit.disabled"),
    config: rules ? structuredClone(rules) : null,
    defaults: structuredClone(defaults),
    svnlook: rules ? "/opt/homebrew/bin/svnlook" : null,
    files: present ? [RULES_SH, RULES_CONF] : [],
    chained_original: files.has("pre-commit.local") ? "pre-commit.local" : null,
    existing_pre_commit: files.get("pre-commit") && !files.get("pre-commit")!.ours ? "pre-commit" : null,
    existing_sample: sampleOf("pre-commit"),
    modified: modifiedRules(),
    permission_issues: [],
  };
}
function messageStatus(): HookMessageStatus {
  const present = !!message && files.has(MSG_SH);
  return {
    platform: "unix",
    installed: present && !!files.get("post-commit")?.ours,
    disabled: present && files.has("post-commit.disabled"),
    config: message ? { ...message } : null,
    defaults: { message: "提交成功，版本 {rev}。" },
    files: present ? [MSG_SH, MSG_CONF] : [],
    chained_original: files.has("post-commit.local") ? "post-commit.local" : null,
    existing_post_commit: files.get("post-commit") && !files.get("post-commit")!.ours ? "post-commit" : null,
    existing_sample: sampleOf("post-commit"),
    modified: [],
    permission_issues: [],
  };
}

export function hookMock(cmd: string, a: Record<string, any>, env: HookEnv): unknown {
  const name: string = a.name;
  seed(env.scenario);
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
    case "hook_rules_get":
      return rulesStatus();
    case "hook_rules_save": {
      const edited = modifiedRules();
      if (edited.length && !a.confirmOverwrite) return { saved: false, needs_confirm: true, modified: edited, status: rulesStatus() };
      if (edited.length) backup(RULES_SH);
      rules = structuredClone(a.config);
      files.set(RULES_SH, { content: rulesScript, ours: true });
      files.set(RULES_CONF, { content: "# OpenSvn commit rules config.\n", ours: true });
      moveAside("pre-commit");
      files.set("pre-commit", chain("OPENSVN-PRE-COMMIT-CHAIN"));
      files.delete("pre-commit.disabled");
      return { saved: true, needs_confirm: false, modified: edited, status: rulesStatus() };
    }
    case "hook_rules_remove": {
      const edited = modifiedRules();
      if (edited.length && !a.confirmOverwrite) return { saved: false, needs_confirm: true, modified: edited, status: rulesStatus() };
      if (edited.length) backup(RULES_SH);
      rules = null;
      files.delete(RULES_SH);
      files.delete(RULES_CONF);
      removeChain("pre-commit");
      return { saved: true, needs_confirm: false, modified: edited, status: rulesStatus() };
    }
    case "hook_message_get":
      return messageStatus();
    case "hook_message_save":
      message = { ...a.config };
      files.set(MSG_SH, { content: "#!/bin/sh\n# OPENSVN-POST-MESSAGE\nexit 86\n", ours: true });
      files.set(MSG_CONF, { content: "# OpenSvn post-commit message config.\n", ours: true });
      moveAside("post-commit");
      files.set("post-commit", chain("OPENSVN-POST-MESSAGE-CHAIN"));
      files.delete("post-commit.disabled");
      return { saved: true, needs_confirm: false, modified: [], status: messageStatus() };
    case "hook_message_remove":
      message = null;
      files.delete(MSG_SH);
      files.delete(MSG_CONF);
      removeChain("post-commit");
      return { saved: true, needs_confirm: false, modified: [], status: messageStatus() };
    default:
      return undefined;
  }
}
