/** Demo settings, accounts and records for the hook forms. */
import type { HookName, HookPeriod, PreCommitCfg } from "../api/types";

const nobody = () => ({ allowed: [] as string[], exceptions: [] as string[], periods: [] as HookPeriod[] });
const off = () => ({ enabled: false, url: "" });
export const offHours = (): HookPeriod[] => [
  { days: [1, 2, 3, 4, 5], start: "00:00", end: "09:00" },
  { days: [1, 2, 3, 4, 5], start: "18:00", end: "24:00" },
  { days: [6, 7], start: "00:00", end: "24:00" },
];
const rules = () => ({
  require_message: { enabled: false, min_chars: 5, message: "请写提交说明（至少 5 个字）。" },
  ticket: { enabled: false, format: "{KEY}-{n}", regex: false, message: "提交说明里要写单号，例如 PROJ-123。" },
  max_file_size: { enabled: false, max_bytes: 10 * 1024 * 1024, message: "有文件超过大小上限，不能提交：" },
  forbidden_extensions: { enabled: false, extensions: [] as string[], message: "这些类型的文件不能提交：" },
});

export const FORM_DEFAULTS: Record<HookName, any> = {
  "start-commit": { ...nobody(), message: "现在不能提交。" },
  "pre-commit": { rules: rules(), guard: null, dirs: [] },
  "post-commit": { message_enabled: false, message: "提交成功，版本 {rev}。", notify: off() },
  "pre-revprop-change": { mode: "own", allowed: [], message: "只能修改自己提交的版本说明。" },
  "post-revprop-change": { log: true, notify: off() },
  "pre-lock": { allowed: [], paths: [], extensions: [], forbid_steal: false, steal_exceptions: [], message: "不能锁定这个文件。" },
  "post-lock": { log: true, notify: off() },
  "pre-unlock": { restrict: true, allowed: [], message: "不能强行解开别人的锁。" },
  "post-unlock": { log: true, notify: off() },
};

// ---- accounts: 200 users, 30 groups ----
const SEED = ["zhou.mh", "gao.yuan", "lin.zy", "chen.sq", "xu.jn", "wang.lei", "ci-build"];
const FAMILY = ["li", "zhang", "liu", "yang", "huang", "zhao", "wu", "zhu", "sun", "ma", "hu", "guo", "he", "luo", "liang", "song", "tang", "han", "feng", "deng"];
const GIVEN = ["na", "wei", "min", "jing", "qiang", "lei", "yan", "jun", "ting", "hao"];
export const users = [...SEED, ...FAMILY.flatMap((f) => GIVEN.map((g) => `${f}.${g}`))].slice(0, 200).map((name, i) => ({ name, enabled: i % 37 !== 36 }));

const NAMED: [string, string[]][] = [
  ["admins", ["zhou.mh", "gao.yuan"]],
  ["dev", ["lin.zy", "chen.sq", "xu.jn", "wang.lei"]],
  ["ci", ["ci-build"]],
  ["release", ["gao.yuan", "lin.zy", "li.na"]],
  ["design", ["zhang.wei", "liu.min"]],
  ["qa", ["yang.jing", "huang.qiang", "zhao.lei"]],
];
const MORE = ["ios", "android", "web", "backend", "data", "ops", "security", "docs", "pm", "support", "finance", "settlement", "payment", "coupon", "report", "gateway", "search", "infra", "mobile", "growth", "risk", "billing", "audit", "intern"];
export const groups = [
  ...NAMED.map(([name, members]) => ({ name, members })),
  ...MORE.map((name, i) => ({ name, members: users.slice(20 + i * 6, 26 + i * 6).map((u) => u.name) })),
];

// ---- the generated scripts ----
export const formScript = (name: string) =>
  name === "opensvn-commit-rules.sh"
    ? '#!/bin/sh\n# OPENSVN-COMMIT-RULES\n# pre-commit check: message, ticket number, file size, file types.\nREPOS="$1"\nTXN="$2"\nexit 0\n'
    : `#!/bin/sh\n# 由 OpenSvn 生成：${name}\nexit 0\n`;

/** The script files the settings of `hook` are written into. */
export function scriptOf(hook: string, config: any): [string, string][] {
  const names: string[] = [];
  if (hook === "pre-commit") {
    if (config && Object.values(config.rules).some((r: any) => r.enabled)) names.push("opensvn-commit-rules.sh");
    if (config?.dirs.length) names.push("opensvn-dir-rules.sh");
  } else if (hook === "post-commit") names.push("opensvn-post-message.sh");
  else names.push(`opensvn-${hook}.sh`);
  return names.map((n) => [n, formScript(n)]);
}

export function noRule(hook: string, c: any): boolean {
  if (hook === "pre-commit") return !c.guard && !Object.values(c.rules).some((r: any) => r.enabled) && !c.dirs.some((r: any) => r.enabled);
  if (hook === "post-commit") return !c.message_enabled && !c.notify.enabled;
  if (hook === "pre-lock") return !c.allowed.length && !c.forbid_steal && !c.paths.length && !c.extensions.length;
  if (hook === "pre-unlock") return !c.restrict;
  if (hook.startsWith("post-")) return !c.log && !c.notify.enabled;
  return false;
}

// ---- scenarios ----
const WEBHOOK = "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=8f3a1c62-4b9e-4d07-a5c1-2e7f90b6d314";
const dir = (id: string, name: string, path: string, extra: object = {}) => ({
  id,
  enabled: true,
  name,
  path,
  recursive: true,
  allowed: ["@release"],
  exceptions: ["zhou.mh"],
  periods: offHours(),
  message: "这个时间段只有发布组可以提交到这个目录。",
  ...extra,
});

function preCommit(many: boolean): PreCommitCfg {
  const r = rules();
  r.require_message.enabled = r.ticket.enabled = r.max_file_size.enabled = r.forbidden_extensions.enabled = true;
  r.forbidden_extensions.extensions = ["exe", "dll", "zip"];
  const dirs = [
    dir("r1", "发布分支非工作时间保护", "/branches/release"),
    dir("r2", "结算模块只限结算组", "/trunk/services/settlement", { allowed: ["@settlement", "lin.zy"], exceptions: [], periods: [], message: "结算模块只有结算组可以提交。" }),
    dir("r3", "设计源文件夜间锁定", "/design/source", { enabled: false, allowed: ["@design"], exceptions: [], periods: [{ days: [1, 2, 3, 4, 5], start: "22:00", end: "06:00" }] }),
  ];
  const AREAS = ["gateway", "payment", "coupon", "report", "search", "billing", "audit", "risk", "data", "web", "ios"];
  if (many)
    for (let i = dirs.length; i < 25; i++) {
      const area = AREAS[i % AREAS.length];
      dirs.push(dir(`r${i + 1}`, `${area} 第 ${Math.floor(i / AREAS.length) + 1} 组目录`, `/trunk/services/${area}/module-${i}`, { allowed: [`@${area}`], exceptions: [] }));
    }
  return { rules: r, guard: null, dirs };
}

interface Preset {
  remove: string[];
  files: [string, string][];
  forms: [HookName, object][];
  off: HookName[];
  edited: string[];
  /** Settings files that are there but cannot be read. */
  unreadable?: string[];
}
const local = "#!/bin/sh\n# 原来的提交检查：trunk 上不允许提交 .orig 文件\n\"$SVNLOOK\" changed -t \"$2\" \"$1\" | grep -q '\\.orig$' && exit 1\nexit 0\n";
const brokenLocal = ["#!/bin/sh", "# 原来的提交检查", 'REPOS="$1"', 'TXN="$2"', "", "# 单号检查", 'LOG=$("$SVNLOOK" log -t "$TXN" "$REPOS")', "", 'case "$LOG" in', "  *) ;;", "esac", "", "# 多出来的一个 fi", "fi", "exit 0", ""].join("\n");

const full = (many = false): Preset => ({
  remove: ["pre-lock"],
  files: [["pre-commit", local]],
  forms: [
    ["start-commit", { allowed: ["@admins", "@release"], exceptions: ["ci-build"], periods: offHours(), message: "现在是非工作时间，只有发布组和管理员可以提交。" }],
    ["pre-commit", preCommit(many)],
    ["pre-revprop-change", { mode: "own_or_listed", allowed: ["@admins"], message: "只能修改自己提交的版本说明。" }],
    ["pre-lock", { allowed: ["@design"], paths: ["/design"], extensions: ["psd", "sketch"], forbid_steal: true, steal_exceptions: ["@admins"], message: "只有设计组可以锁定设计文件。" }],
    ["pre-unlock", { restrict: false, allowed: [], message: "不能强行解开别人的锁。" }],
    ["post-commit", { message_enabled: true, message: "已提交 r{rev}，构建流水线已经开始。", notify: { enabled: true, url: WEBHOOK } }],
    ["post-lock", { log: true, notify: off() }],
    ["post-unlock", { log: true, notify: off() }],
  ],
  off: ["post-unlock"],
  edited: [],
});

export const presets = {
  of(scenario: string): Preset | null {
    if (scenario === "srv-hooks-full" || scenario === "srv-hooks-applyfail" || scenario === "srv-hooks-slow") return full();
    if (scenario === "srv-hooks-many") return full(true);
    if (scenario === "srv-hooks-error") return { ...full(), files: [["pre-commit", brokenLocal]] };
    if (scenario === "srv-hooks-manual") return { ...full(), edited: ["opensvn-commit-rules.sh", "opensvn-pre-lock.sh"] };
    if (scenario === "srv-hooks-unreadable") return { ...full(), unreadable: ["opensvn-merge-guard.conf", "opensvn-dir-rules.conf", "opensvn-pre-lock.conf"] };
    if (scenario === "srv-hooks-empty" || scenario === "srv-hooks-new") return { remove: ["pre-commit", "pre-lock"], files: [], forms: [], off: [], edited: [] };
    return null;
  },
  notify(scenario: string, hook: string) {
    return scenario === "srv-hooks-error" && hook === "post-commit" ? { ok: false, time: "2026-12-23T11:02:18+08:00", error: "连不上通知地址（curl 退出码 7）" } : null;
  },
};

export function records(scenario: string, hook: string): string[] {
  if (!presets.of(scenario)) return [];
  if (hook === "post-revprop-change")
    return ["2026-12-22 17:40:11\tchen.sq\tr1284\tsvn:log\t修改\t旧：修复结算\t新：PROJ-214 修复结算金额舍入", "2026-12-19 09:12:05\tzhou.mh\tr1271\tsvn:log\t修改\t旧：update\t新：PROJ-198 升级网关依赖"];
  if (hook === "post-lock") return ["2026-12-23 10:21:37\tzhang.wei\t锁定\t/design/home.psd", "2026-12-22 15:03:02\tliu.min\t锁定\t/design/icons.sketch"];
  if (hook === "post-unlock") return ["2026-12-22 18:44:50\tzhang.wei\t解锁\t/design/home.psd"];
  return [];
}
