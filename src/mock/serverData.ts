import { hookMock, preCommitOff } from "./hookData";
// Demo data for server management (npm run dev:mock). Names, users and numbers follow
// DesignMockups/server/srv-data.js; nothing here reaches a real server.
import type {
  AdminRepo,
  AuthzPreview,
  AuthzSaveResult,
  AuthzSnapshot,
  BackupRestoreResult,
  CreatedCredential,
  AdminRepoInfo,
  AuthzBackup,
  AuthzMoved,
  AuthzParsed,
  AuthzRule,
  AuthzSection,
  BackupEntry,
  CommandError,
  HookConfig,
  HookPreview,
  HookSelftest,
  HookStatus,
  ServerNode,
  ServerStatus,
  SshProbeResult,
  ServerToolsReport,
  UsersOverview,
} from "../api/types";

const ROOT = "/Users/linzhiyuan/SvnRepos";

// Every demo time hangs off "now", so the relative dates on screen (今天 11:20, 昨天 18:02) stay true.
const MB = 1024 ** 2;
const GB = 1024 ** 3;
const dayAt = (daysAgo: number, h: number, m: number) => {
  const d = new Date();
  d.setHours(h, m, 0, 0);
  d.setDate(d.getDate() - daysAgo);
  return d;
};
const unix = (d: Date) => Math.floor(d.getTime() / 1000);
const iso = (d: Date) => d.toISOString().replace(/\.\d+Z$/, "Z");
const p2 = (n: number) => String(n).padStart(2, "0");
const stamp = (d: Date) => `${d.getFullYear()}${p2(d.getMonth() + 1)}${p2(d.getDate())}-${p2(d.getHours())}${p2(d.getMinutes())}${p2(d.getSeconds())}`;

export const node: ServerNode = {
  id: "local",
  kind: "local",
  name: "这台电脑",
  root: ROOT,
  port: 3690,
  backup_dir: "/Users/linzhiyuan/SvnBackups",
  schedule: { enabled: true, time: "12:30", keep: 7, weekdays: [], last_run: null },
  listen: "all",
  tools_dir: "",
};

/** A remote node for the demo data (DesignMockups/server: 运营内网); `server_nodes` lists it after the local one. */
export const sshNode: ServerNode = {
  id: "ssh-3f8a21c4",
  kind: "ssh",
  name: "运营内网",
  root: "/srv/svn",
  port: 3690,
  backup_dir: "/srv/svn-backup",
  schedule: { enabled: false, time: "03:00", keep: 7, weekdays: [], last_run: null },
  listen: "all",
  tools_dir: "",
  host: "10.20.8.14",
  ssh_port: 22,
  user: "ops",
  auth: "key",
  key_path: "~/.ssh/id_ed25519",
};

/** A second remote node, only listed by the srv-nodes demo (which remote nodes get connected). */
const sshNode2: ServerNode = { ...sshNode, id: "ssh-77b0d2e9", name: "备份机房", host: "10.20.9.30" };

const sshFingerprint = { algo: "ED25519", sha256: "q3J8vXk0d2bQe7mR1tYw5LcN9sHf4GzPaUo6KiE2jVw" };
const sshNewFingerprint = { algo: "ED25519", sha256: "Zt0pR6mWq1kD8vXy3NbC5eLh7JfA2sGu9TiO4oPa1Ec" };

const toolsOut = "svnadmin  1.14.1  /usr/bin/svnadmin\nsvnserve  1.14.1  /usr/bin/svnserve\nsvnlook  1.14.1  /usr/bin/svnlook";
/** The four steps of a connection check; `fail` names the scenario that stops at one of them. */
const sshProbe = (fail: string | null): SshProbeResult => {
  const ok: SshProbeResult["steps"] = [
    { key: "connect", ok: true },
    { key: "auth", ok: true },
    { key: "tools", ok: true, output: toolsOut },
    { key: "root", ok: true, output: "/srv/svn" },
  ];
  switch (fail) {
    case "unknown":
      return { steps: [{ key: "connect", ok: false, kind: "ssh_host_unknown", message: "第一次连接 10.20.8.14，需要先确认它的指纹" }], fingerprint: sshFingerprint };
    case "changed":
      return { steps: [{ key: "connect", ok: false, kind: "ssh_host_changed", message: "10.20.8.14 的主机指纹变了" }], fingerprint: sshNewFingerprint, old_fingerprint: sshFingerprint };
    case "unreach":
      return { steps: [{ key: "connect", ok: false, kind: "ssh_unreachable", message: "ssh: connect to host 10.20.8.14 port 22: Operation timed out" }] };
    case "auth":
      return { steps: [ok[0], { key: "auth", ok: false, kind: "ssh_auth_failed", message: "ops@10.20.8.14: Permission denied (publickey,password)." }], fingerprint: sshFingerprint };
    case "nosvn":
      return {
        steps: [ok[0], ok[1], { key: "tools", ok: false, kind: "tool_missing", message: "服务器上找不到 svnadmin、svnlook", missing: ["svnadmin", "svnlook"], output: "svnadmin  没有找到\nsvnlook  没有找到\nsvnserve  1.14.1  /usr/bin/svnserve", fix_command: "sudo apt install subversion", fix_note: "检测到 Ubuntu 22.04。安装要用 sudo，OpenSvn 不会替你执行" }],
        fingerprint: sshFingerprint,
      };
    case "perm":
      return {
        steps: [ok[0], ok[1], ok[2], { key: "root", ok: false, message: "ops 没有权限读 /srv/svn/ops-console/conf/authz", fix_command: "sudo usermod -aG svn ops", fix_note: "改完要断开重连 SSH 才生效" }],
        fingerprint: sshFingerprint,
      };
    default:
      return { steps: ok, fingerprint: sshFingerprint, os: "Linux", root_found: "/srv/svn" };
  }
};

export const tools: ServerToolsReport = {
  tools: [
    { name: "svnadmin", required: true, found: { name: "svnadmin", path: "/opt/homebrew/bin/svnadmin", version: "1.14.5" } },
    { name: "svnserve", required: true, found: { name: "svnserve", path: "/opt/homebrew/bin/svnserve", version: "1.14.5" } },
    { name: "svnlook", required: true, found: { name: "svnlook", path: "/opt/homebrew/bin/svnlook", version: "1.14.5" } },
    { name: "svnmucc", required: false, found: { name: "svnmucc", path: "/opt/homebrew/bin/svnmucc", version: "1.14.5" } },
    { name: "svnauthz", required: false, found: null },
  ],
  missing: [],
  install: null,
};

export const status: ServerStatus = {
  state: "running",
  pid: 48213,
  port: 3690,
  root: ROOT,
  started_at: unix(new Date()) - 8040,
  uptime_secs: 8040,
  local_url: "svn://127.0.0.1",
  lan_urls: ["svn://192.168.1.23"],
  lan_addresses: ["192.168.1.23"],
};

export const repos: AdminRepo[] = [
  { name: "team-docs", path: `${ROOT}/team-docs`, size_bytes: 86 * MB, youngest: 412, last_date: iso(dayAt(0, 11, 20)), last_author: "lin.zy", last_message: "补充对账差异处理流程的截图", uuid: "6f1c2a90-3b7e-4d55-9c1a-2e8f4b7d0c13" },
  { name: "settle-sandbox", path: `${ROOT}/settle-sandbox`, size_bytes: 214 * MB, youngest: 1093, last_date: iso(dayAt(1, 18, 2)), last_author: "lin.zy", last_message: "试验阶梯费率的新算法", uuid: "a83d5e12-90c4-4f1b-b6e2-7c4d1a9f5e08" },
  { name: "design-assets", path: `${ROOT}/design-assets`, size_bytes: 2.4 * GB, youngest: 287, last_date: iso(dayAt(4, 15, 44)), last_author: "xu.jn", last_message: "结算单模板 v3 设计稿", uuid: "0c9b7f34-1d2e-4a6b-8f50-3e1c9d7a2b64" },
];

const OPS = "/srv/svn";
export const opsRepos: AdminRepo[] = [
  { name: "ops-console", path: `${OPS}/ops-console`, size_bytes: 1.8 * GB, youngest: 3310, last_date: iso(dayAt(0, 15, 2)), last_author: "zhou.mh", last_message: "优惠券模板列表支持按渠道筛选", uuid: "d4e1b7a2-6c35-4f08-9b1d-58a2e3c7f901" },
  { name: "coupon-engine", path: `${OPS}/coupon-engine`, size_bytes: 640 * MB, youngest: 1287, last_date: iso(dayAt(0, 10, 41)), last_author: "gao.yuan", last_message: "叠加券的互斥规则改为配置", uuid: "7a2c9e41-0b6d-43f5-a8e7-1f3d5c9b2e60" },
  { name: "report-center", path: `${OPS}/report-center`, size_bytes: 312 * MB, youngest: 904, last_date: iso(dayAt(2, 9, 30)), last_author: "chen.sq", last_message: "日报导出改为异步任务", uuid: "3b8f0d65-e2a1-4c97-b5d3-9a6e1f2c8d47" },
  { name: "infra-scripts", path: `${OPS}/infra-scripts`, size_bytes: 18 * MB, youngest: 226, last_date: iso(dayAt(7, 20, 15)), last_author: "zhou.mh", last_message: "备份脚本保留天数改为 14", uuid: "e5c1a3f7-4d29-4b80-9e6a-0c7b2d8f1a35" },
];

export const repoInfo = (name: string): AdminRepoInfo => ({
  ...(repos.find((r) => r.name === name) ?? repos[0]),
  fs_format: 8,
  anon_access: "none",
  auth_access: "write",
  password_db: "../../conf/passwd",
  authz_db: "../../conf/authz",
  has_hooks: [],
});

export const users: UsersOverview = {
  users: [
    { name: "zhou.mh", groups: ["admins"], disabled: false },
    { name: "gao.yuan", groups: ["admins"], disabled: false },
    { name: "lin.zy", groups: ["dev"], disabled: false },
    { name: "chen.sq", groups: ["dev"], disabled: false },
    { name: "xu.jn", groups: ["dev"], disabled: false },
    { name: "wang.lei", groups: ["dev"], disabled: false },
    { name: "ci-build", groups: ["ci"], disabled: false },
  ],
  groups: [
    { name: "admins", members: ["zhou.mh", "gao.yuan"] },
    { name: "dev", members: ["lin.zy", "chen.sq", "xu.jn", "wang.lei"] },
    { name: "ci", members: ["ci-build"] },
  ],
  passwd: { path: `${ROOT}/conf/passwd`, exists: true, used_by: ["team-docs", "settle-sandbox", "design-assets"] },
  authz: { path: `${ROOT}/conf/authz`, exists: true, used_by: ["team-docs", "settle-sandbox", "design-assets"] },
  plain_text_passwords: true,
};

const rule = (principal: string, access: AuthzRule["access"]): AuthzRule => ({ principal, access });
const section = (path: string, rules: AuthzRule[], line: number): AuthzSection => ({ repo: null, path, rules, line });

export const authzText = `[groups]
admins = zhou.mh, gao.yuan
dev = lin.zy, chen.sq, xu.jn, wang.lei
ci = ci-build

[/]
@admins = rw
@dev = r
@ci = r
* =

[/trunk]
@dev = rw

[/branches]
@dev = rw

[/tags]
@ci = rw
`;

export const authzParsed: AuthzParsed = {
  groups: [
    { name: "admins", members: ["zhou.mh", "gao.yuan"], line: 2 },
    { name: "dev", members: ["lin.zy", "chen.sq", "xu.jn", "wang.lei"], line: 3 },
    { name: "ci", members: ["ci-build"], line: 4 },
  ],
  aliases: [],
  sections: [
    section("/", [rule("@admins", "rw"), rule("@dev", "r"), rule("@ci", "r"), rule("*", "")], 6),
    section("/trunk", [rule("@dev", "rw")], 12),
    section("/branches", [rule("@dev", "rw")], 15),
    section("/tags", [rule("@ci", "rw")], 18),
  ],
  errors: [],
};

const authzBackupTimes = [dayAt(0, 15, 32), dayAt(0, 10, 5), dayAt(3, 17, 48)];
export const authzBackups: AuthzBackup[] = [
  { id: `authz.bak-${stamp(authzBackupTimes[0])}`, time: unix(authzBackupTimes[0]), size_bytes: 214 },
  { id: `authz.bak-${stamp(authzBackupTimes[1])}`, time: unix(authzBackupTimes[1]), size_bytes: 198 },
  { id: `authz.bak-${stamp(authzBackupTimes[2])}`, time: unix(authzBackupTimes[2]), size_bytes: 180 },
];

export const hookConfig: HookConfig = {
  admins: ["zhou.mh", "gao.yuan"],
  protected: ["/trunk"],
  message: "只有管理员可以把分支合并到 trunk。请联系 zhou.mh 或 gao.yuan 代为合并。",
};

export const hookStatus: HookStatus = {
  platform: "unix",
  installed: false,
  config: null,
  svnlook: null,
  chained_original: null,
  existing_pre_commit: null,
  files: [],
  backups: [],
  permission_issues: [],
  disabled: false,
  outdated: false,
  modified: false,
  non_ascii_unprotected: false,
};

const bak = (id: string, d: Date, size: number, revision: number | null, how: BackupEntry["how"], ok = true, error: string | null = null): BackupEntry => ({
  repo: "team-docs",
  id,
  path: `/Users/linzhiyuan/SvnBackups/team-docs/${id}`,
  time: unix(d),
  size_bytes: ok ? size : 0,
  revision,
  how,
  ok,
  error,
});
export const backups: BackupEntry[] = [
  bak(stamp(dayAt(0, 9, 0)), dayAt(0, 9, 0), 86 * MB, 412, "scheduled"),
  bak(stamp(dayAt(1, 9, 0)), dayAt(1, 9, 0), 85 * MB, 405, "scheduled"),
  bak(stamp(dayAt(2, 16, 40)), dayAt(2, 16, 40), 85 * MB, 399, "manual"),
  bak(stamp(dayAt(2, 9, 0)), dayAt(2, 9, 0), 0, null, "scheduled", false, "磁盘空间不足"),
];

export function err(kind: CommandError["kind"], message: string): CommandError {
  return { kind, code: null, message };
}

/** A fresh strong-looking password for demo "create user" results. */
export const demoPassword = "Kp7ruXe29qLm4Tzc";

const DEMO_SHA = "7d1c0f5e9a3b4c2d8e6f0a1b3c5d7e9f1a2b4c6d8e0f1a3b5c7d9e1f2a4b6c8d";

const scenario = (() => {
  const n = new URLSearchParams(window.location.search).get("scenario") ?? "";
  return n.replace(/-(dark|small)$/, "");
})();
const has = (k: string) => scenario === k || scenario.startsWith(`${k}-`);

// ---- authz: a small parser / writer so the demo table really edits ----
const RANK: Record<string, number> = { "": 0, r: 1, rw: 2 };
export function parseAuthz(text: string): AuthzParsed {
  const out: AuthzParsed = { groups: [], aliases: [], sections: [], errors: [] };
  let cur: AuthzSection | "groups" | null = null;
  text.split("\n").forEach((raw, i) => {
    const line = raw.trim();
    const no = i + 1;
    if (!line || line.startsWith("#")) return;
    const sec = line.match(/^\[(.*)\]$/);
    if (sec) {
      if (sec[1] === "groups") cur = "groups";
      else {
        const m = sec[1].match(/^([^/:]+):(\/.*)$/);
        cur = { repo: m ? m[1] : null, path: m ? m[2] : sec[1], rules: [], line: no };
        out.sections.push(cur);
      }
      return;
    }
    const kv = line.match(/^([^=]+?)\s*=\s*(.*)$/);
    if (!kv || cur === null) {
      out.errors.push({ line: no, message: `svnauthz: E220003: Malformed line '${line}'` });
      return;
    }
    if (cur === "groups") out.groups.push({ name: kv[1], members: kv[2].split(",").map((x) => x.trim()).filter(Boolean), line: no });
    else cur.rules.push({ principal: kv[1], access: kv[2].trim() as AuthzRule["access"] });
  });
  const known = new Set(out.groups.map((g) => g.name));
  out.sections.forEach((sc) =>
    sc.rules.forEach((r) => {
      if (r.principal.startsWith("@") && !known.has(r.principal.slice(1))) out.errors.push({ line: sc.line, message: `svnauthz: E220003: An authz rule refers to group '${r.principal.slice(1)}', which is undefined` });
    }),
  );
  return out;
}
export function writeAuthz(p: AuthzParsed): string {
  const L = ["[groups]", ...p.groups.map((g) => `${g.name} = ${g.members.join(", ")}`), ""];
  for (const sc of p.sections) {
    if (!sc.rules.length) continue;
    L.push(`[${sc.repo ? `${sc.repo}:` : ""}${sc.path}]`, ...sc.rules.map((r) => `${r.principal} = ${r.access}`.replace(/ $/, "")), "");
  }
  while (L[L.length - 1] === "") L.pop();
  return `${L.join("\n")}\n`;
}
const parent = (p: string) => (p === "/" ? null : p.lastIndexOf("/") === 0 ? "/" : p.slice(0, p.lastIndexOf("/")));
export function lineDiff(a: string, b: string): string {
  const x = a.split("\n");
  const y = b.split("\n");
  const dp = Array.from({ length: x.length + 1 }, () => new Array<number>(y.length + 1).fill(0));
  for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) dp[i][j] = x[i] === y[j] ? dp[i + 1][j + 1] + 1 : Math.max(dp[i + 1][j], dp[i][j + 1]);
  const ops: string[] = [];
  let i = 0;
  let j = 0;
  while (i < x.length || j < y.length) {
    if (i < x.length && j < y.length && x[i] === y[j]) ops.push(` ${x[i++]}`), j++;
    else if (j < y.length && (i >= x.length || dp[i][j + 1] > dp[i + 1][j])) ops.push(`+${y[j++]}`);
    else ops.push(`-${x[i++]}`);
  }
  const keep = ops.map((o, k) => o[0] !== " " || ops.slice(Math.max(0, k - 2), k + 3).some((q) => q[0] !== " "));
  const out: string[] = [];
  ops.forEach((o, k) => {
    if (keep[k]) out.push(o);
    else if (out.length && out[out.length - 1] !== "@@") out.push("@@");
  });
  return out.some((o) => o[0] !== " " && o !== "@@") ? `--- a/conf/authz\n+++ b/conf/authz\n${out.join("\n")}\n` : "";
}

/** `[/path]` sections whose folders only team-docs has, and one rule of settle-sandbox for a folder it lacks (srv-acl-paths). */
function pathsAuthz(): string {
  const shared = ["/appleTree", "/appleTree/README.md", "/appleTree/tags/1.0", "/importTree/trunk"].map((p) => `\n[${p}]\n@dev = rw\n`);
  return `${shared.join("")}\n[settle-sandbox:/release]\n@dev = r\n`;
}
/** What a path is in HEAD: everything is a folder, except in the srv-acl-paths demo. */
function pathKind(repo: string, path: string): "dir" | "file" | null {
  if (!has("srv-acl-paths")) return "dir";
  if (path === "/release") return null;
  if (path.startsWith("/appleTree") || path.startsWith("/importTree")) return repo !== "team-docs" ? null : path.endsWith(".md") ? "file" : "dir";
  return "dir";
}

/** Mutable demo state: svnserve runs until the demo stops it. */
export const live = {
  status: has("srv-local-stopped") || has("srv-local-setup") ? { ...status, state: "stopped" as const, pid: null, started_at: null, uptime_secs: null } : has("srv-local-busy") ? { ...status, state: "port_in_use" as const, pid: null, started_at: null, uptime_secs: null } : { ...status },
  hook: (has("srv-hook-outdated")
    ? { ...hookStatus, installed: true, outdated: true, non_ascii_unprotected: true, config: { ...hookConfig, protected: ["/trunk", "/发布版本"] }, svnlook: "/opt/homebrew/bin/svnlook" }
    : { ...hookStatus }) as HookStatus,
  users: JSON.parse(JSON.stringify(users)) as UsersOverview,
  authz: has("srv-acl-paths") ? authzText + pathsAuthz() : authzText,
  backups: backups.map((b) => ({ ...b })),
  repos: has("srv-local-setup") ? ([] as AdminRepo[]) : repos.slice(0, has("srv-local-one") ? 1 : repos.length).map((r) => ({ ...r })),
  hookCfg: hookConfig,
  seq: 1,
  permFixed: false,
  sshTrusted: false,
};
/** Which step of a connection check the demo fails at (`null`: all four pass). */
const sshFail = (): string | null => {
  for (const k of ["unreach", "auth", "nosvn", "perm"]) if (has(`srv-node-${k}`)) return k;
  if (live.sshTrusted) return null;
  return has("srv-node-fp-changed") ? "changed" : "unknown";
};
const wait = (ms: number) => new Promise((r) => window.setTimeout(r, ms));
const mkHookFiles = (cfg: HookConfig): HookPreview["files"] => [
  { name: "pre-commit", role: "chain", content: ["#!/bin/sh", "# 由 OpenSvn 改写：按顺序运行下面的检查，任何一个拒绝，提交就被拒绝", 'DIR="$(dirname "$0")"', '"$DIR/opensvn-merge-guard.sh" "$1" "$2" || exit 1', "exit 0"].join("\n") },
  { name: "opensvn-merge-guard.sh", role: "guard", content: ["#!/bin/sh", "# 由 OpenSvn 生成：只允许管理员合并", 'REPOS="$1"', 'TXN="$2"', "exit 0"].join("\n") },
  { name: "opensvn-merge-guard.conf", role: "config", content: ["# 只允许管理员合并：由 OpenSvn 管理", `ADMINS="${cfg.admins.join(" ")}"`, `TARGETS="${cfg.protected.join(" ")}"`, `MESSAGE="${cfg.message}"`].join("\n") },
];

/** A repository an import made (demo). */
export function addDemoRepo(node: string, repo: AdminRepo) {
  (node === "local" ? live.repos : opsRepos).push(repo);
}

/** The demo answer of a server-management method, or `undefined` when it is not one. */
export function serverMock(cmd: string, a: Record<string, any>): unknown | Promise<unknown> {
  const fromHooks = hookMock(cmd, a, { scenario, guard: () => live.hook.installed, guardConfig: () => (live.hook.installed ? live.hook.config : null), err });
  if (fromHooks !== undefined) return fromHooks;
  switch (cmd) {
    case "server_nodes":
      return has("srv-nodes") ? [node, sshNode, sshNode2] : [node, sshNode];
    case "server_node_set":
      if (a.node === sshNode.id) {
        Object.assign(sshNode, a.patch);
        return { ...sshNode };
      }
      Object.assign(node, a.patch, { schedule: { ...node.schedule, ...(a.patch?.schedule ?? {}) } });
      return { ...node };
    case "server_node_probe":
      return wait(has("srv-node-scan") ? 60_000 : 300).then(() => sshProbe(sshFail()));
    case "server_node_add": {
      const fail = sshFail();
      return wait(has("srv-node-scan") ? 60_000 : 600).then(() => ({ saved: !fail, node: fail ? null : { ...sshNode }, probe: sshProbe(fail) }));
    }
    case "server_node_trust":
      live.sshTrusted = true;
      return { trusted: true };
    case "server_node_remove":
      if (a.node === node.id) throw err("other", "本机节点不能删除");
      return { removed: true };
    case "server_tools":
      return has("srv-local-nf")
        ? ({
            tools: tools.tools.map((t) => ({ ...t, found: null })),
            missing: ["svnadmin", "svnserve", "svnlook"],
            install: { method: "brew", command: "brew install subversion", url: null, note: "已检测到 Homebrew。安装在你自己的 Homebrew 目录里，不需要管理员密码，装好后 svn、svnadmin、svnserve 都在。" },
          } satisfies ServerToolsReport)
        : tools;
    case "server_status":
      if (a.node === sshNode.id) {
        if (has("srv-remote-down")) throw { ...err("ssh_unreachable", "ssh: connect to host 10.20.8.14 port 22: Connection refused") };
        return { ...status, state: "running", pid: 412, uptime_secs: 41 * 86400, started_at: null, local_url: "svn://10.20.8.14", lan_urls: [], lan_addresses: [], remote: true, manager: "systemd", message: "运行中（由 systemd 管理）", ssh: "ops@10.20.8.14:22", fingerprint: sshFingerprint, root: "/srv/svn" };
      }
      return node.listen === "local" ? { ...live.status, lan_urls: [], lan_addresses: [] } : live.status;
    case "server_start":
    case "server_stop":
    case "server_autostart":
    case "server_firewall":
      if (a.node === sshNode.id) throw err("remote_managed", "远程 svnserve 由服务器自己管理，OpenSvn 不在这里启动或停止它。");
      return serverMockLocal(cmd, a);
    default:
      return serverMockLocal(cmd, a);
  }
}

function serverMockLocal(cmd: string, a: Record<string, any>): unknown | Promise<unknown> {
  const remote = a.node === sshNode.id;
  if (remote && has("srv-remote-down") && !["server_tools"].includes(cmd)) throw err("ssh_unreachable", "ssh: connect to host 10.20.8.14 port 22: Connection refused");
  if (remote && cmd === "repo_admin_list") return opsRepos;
  if (remote && cmd === "repo_admin_info") return { ...repoInfo(a.name), ...(opsRepos.find((r) => r.name === a.name) ?? opsRepos[0]), path: `${OPS}/${a.name}` };
  if (remote && cmd === "repo_admin_url") return { local: `svn://10.20.8.14/${a.name}`, lan: [] };
  if (remote && cmd === "authz_save" && has("srv-remote-perm"))
    throw { kind: "remote_permission", code: null, message: "ops 没有权限写入：/srv/svn/conf/authz", path: "/srv/svn/conf/authz", fix_command: "sudo chgrp svn /srv/svn/conf/authz && sudo chmod 664 /srv/svn/conf/authz", fix_note: "OpenSvn 不会替你执行 sudo" } satisfies CommandError;
  if (remote && cmd === "repo_admin_delete") {
    if (a.confirm !== a.name) throw err("confirm_mismatch", "输入的仓库名和要删除的不一致，没有删除");
    return { backup: a.backupFirst ? { ...backups[0], repo: a.name, id: stamp(new Date()), how: "before-delete", time: unix(new Date()), path: `${sshNode.backup_dir}/${a.name}/${stamp(new Date())}` } : null };
  }
  switch (cmd) {
    case "server_start":
      if (live.status.state === "port_in_use") throw err("port_in_use", `svnserve: E000048: Can't bind server socket: Address already in use`);
      return wait(500).then(() => (live.status = { ...status, state: "running", port: node.port }));
    case "server_stop":
      live.status = { ...status, state: "stopped", pid: null, started_at: null, uptime_secs: null };
      return live.status;
    case "server_autostart":
      return {
        platform: "macos",
        plist_text: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>cn.opensvn.svnserve</string>\n  <key>ProgramArguments</key>\n  <array>\n    <string>/opt/homebrew/bin/svnserve</string>\n    <string>-d</string><string>--foreground</string>\n    <string>-r</string><string>/Users/linzhiyuan/SvnRepos</string>\n  </array>\n  <key>RunAtLoad</key><true/>\n</dict>\n</plist>\n",
        plist_path: "/Users/linzhiyuan/Library/LaunchAgents/cn.opensvn.svnserve.plist",
        install_commands: ["launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/cn.opensvn.svnserve.plist"],
        remove_commands: ["launchctl bootout gui/$(id -u)/cn.opensvn.svnserve"],
        note: "在 macOS 里登记一个启动项：登录这台 Mac 后自动运行，不用开 OpenSvn。OpenSvn 只生成配置，由你保存并在终端里确认。",
      };
    case "server_firewall":
      return {
        platform: "macos",
        settings_url: "x-apple.systempreferences:com.apple.preference.security?Firewall",
        install_commands: ["sudo /usr/libexec/ApplicationFirewall/socketfilterfw --add /opt/homebrew/bin/svnserve", "sudo /usr/libexec/ApplicationFirewall/socketfilterfw --unblockapp /opt/homebrew/bin/svnserve"],
        remove_commands: [],
        note: "macOS 防火墙开启时会挡住别的电脑连到 svnserve。放行要输入这台 Mac 的登录密码，OpenSvn 不会替你执行。",
      };
    case "repo_admin_list":
      return live.repos;
    case "repo_admin_info":
      return { ...repoInfo(a.name), ...(live.repos.find((r) => r.name === a.name) ?? {}) };
    case "repo_admin_create": {
      if (live.repos.some((r) => r.name === a.name)) throw err("duplicate_name", `已经有叫 ${a.name} 的仓库`);
      const r: AdminRepo = { name: a.name, path: `${ROOT}/${a.name}`, size_bytes: 24e3, youngest: a.standardLayout ? 1 : 0, last_date: a.standardLayout ? iso(new Date()) : null, last_author: a.standardLayout ? "linzhiyuan" : null, last_message: a.standardLayout ? "建立标准目录 trunk、branches、tags" : null, uuid: "9e4b2c71-5a08-4d3f-b61e-2c7a0f8d93b5" };
      return wait(400).then(() => (live.repos.push(r), r));
    }
    case "repo_admin_delete":
      if (a.confirm !== a.name) throw err("confirm_mismatch", "输入的仓库名和要删除的不一致，没有删除");
      live.repos = live.repos.filter((r) => r.name !== a.name);
      return { backup: null };
    case "repo_admin_tree": {
      const dirs: Record<string, string[]> = { "/": ["branches", "tags", "trunk"], "/trunk": ["docs", "src", "tests"] };
      const base: string = a.path === "/" || !a.path ? "/" : String(a.path).replace(/\/+$/, "");
      return (dirs[base] ?? []).map((name) => ({ name, path: `${base === "/" ? "" : base}/${name}` }));
    }
    case "repo_admin_path_kinds":
      if (has("srv-acl-paths-fail")) throw err("other", "svnlook 失败：E000013: Permission denied");
      return (a.paths as string[]).map((path) => ({ path, kind: pathKind(a.repo, path) }));
    case "repo_admin_url":
      return { local: `svn://127.0.0.1/${a.name}`, lan: [`svn://192.168.1.23/${a.name}`] };
    case "users_list":
      return live.users;
    case "users_add": {
      if (live.users.users.some((u) => u.name === a.name)) throw err("duplicate_name", "已经有这个用户");
      live.users.users.push({ name: a.name, groups: [], disabled: false });
      return { name: a.name, password: a.password ?? demoPassword } satisfies CreatedCredential;
    }
    case "users_reset_password":
      return { name: a.name, password: a.password ?? demoPassword } satisfies CreatedCredential;
    case "users_remove":
      live.users.users = live.users.users.filter((u) => u.name !== a.name);
      live.users.groups.forEach((g) => (g.members = g.members.filter((m) => m !== a.name)));
      {
        const p = parseAuthz(live.authz);
        p.groups.forEach((g) => (g.members = g.members.filter((m) => m !== a.name)));
        p.sections.forEach((x) => (x.rules = x.rules.filter((r) => r.principal !== a.name)));
        live.authz = writeAuthz(p);
      }
      return null;
    case "users_group_add":
      live.users.groups.push({ name: a.name, members: [] });
      return null;
    case "users_group_remove":
      live.users.groups = live.users.groups.filter((g) => g.name !== a.name);
      return null;
    case "users_group_set_members": {
      const g = live.users.groups.find((x) => x.name === a.name);
      if (g) g.members = [...a.members];
      live.users.users.forEach((u) => (u.groups = live.users.groups.filter((x) => x.members.includes(u.name)).map((x) => x.name)));
      const p = parseAuthz(live.authz);
      p.groups = live.users.groups.map((x, i) => ({ name: x.name, members: x.members, line: i + 2 }));
      live.authz = writeAuthz(p);
      return null;
    }
    case "authz_get": {
      const parsed = parseAuthz(live.authz);
      return { path: live.users.authz.path, exists: true, text: live.authz, sha256: DEMO_SHA + live.seq, parsed, shared_by: has("srv-acl-shared") ? live.users.authz.used_by : [] } satisfies AuthzSnapshot;
    }
    case "authz_parse":
      return parseAuthz(a.text);
    case "authz_apply_edits": {
      const p = parseAuthz(a.baseText ?? live.authz);
      for (const e of a.edits as { repo: string | null; path: string; rules: AuthzRule[] | null }[]) {
        const at = p.sections.findIndex((x) => x.path === e.path && x.repo === e.repo);
        if (e.rules === null) {
          if (at >= 0) p.sections.splice(at, 1);
        } else if (at >= 0) p.sections[at].rules = e.rules;
        else p.sections.push({ repo: e.repo, path: e.path, rules: e.rules, line: 0 });
      }
      // Sections keep their place in the file; new ones go to the end (as the real backend does).
      return writeAuthz(p);
    }
    case "authz_move_to_repo": {
      const p = parseAuthz(a.text);
      const global = p.sections.find((x) => x.repo === null && x.path === a.path);
      if (!global) throw err("not_found", "没有这一段");
      const own = p.sections.find((x) => x.repo === a.repo && x.path === a.path);
      if (own) {
        own.rules.push(...global.rules.filter((r) => !own.rules.some((o) => o.principal === r.principal || o.principal === "*")));
        p.sections.splice(p.sections.indexOf(global), 1);
      } else global.repo = a.repo;
      return { text: writeAuthz(p), changed: [] } satisfies AuthzMoved;
    }
    case "authz_preview": {
      const parsed = parseAuthz(a.text);
      const root = parsed.sections.find((x) => x.repo === null && x.path === "/");
      const locked = !root || !root.rules.some((r) => r.access === "rw" && !r.principal.startsWith("~"));
      const changedSince = has("srv-acl-review-other") && live.seq === 1;
      return {
        changed: a.text !== live.authz,
        diff: lineDiff(live.authz, a.text),
        errors: parsed.errors,
        validate_output: parsed.errors[0]?.message ?? null,
        valid: parsed.errors.length === 0,
        locked_out: locked,
        locked_repos: locked ? [""] : [],
        changed_since_read: changedSince,
        current_sha256: DEMO_SHA + live.seq,
        new_sha256: DEMO_SHA + (live.seq + 1),
        parsed,
      } satisfies AuthzPreview;
    }
    case "authz_save":
    case "authz_rollback": {
      const text = cmd === "authz_save" ? a.text : authzText;
      return wait(has("srv-acl-saving") ? 60_000 : 500).then(() => {
        live.authz = text;
        live.seq++;
        return { sha256: DEMO_SHA + live.seq, backup: `conf/.opensvn-backup/authz.bak-${stamp(new Date())}` } satisfies AuthzSaveResult;
      });
    }
    case "authz_backups":
      return authzBackups;
    case "authz_backup_text":
      return authzText.replace("@ci = rw", "@ci = rw\n@dev = r");
    case "authz_effective": {
      const p = parseAuthz(live.authz);
      const groups = live.users.users.find((u) => u.name === a.user)?.groups.map((g) => `@${g}`) ?? [];
      for (let path: string | null = a.path; path; path = parent(path)) {
        const mine = (repo: string | null) => p.sections.find((x) => x.path === path && x.repo === repo)?.rules.filter((r) => [...groups, a.user, "*"].includes(r.principal)) ?? [];
        const hit = mine(a.repo ?? null).length ? mine(a.repo ?? null) : mine(null);
        if (hit.length) return { user: a.user ?? null, repo: a.repo ?? "", path: a.path, access: hit.reduce((m, r) => (RANK[r.access] > RANK[m] ? r.access : m), "" as AuthzRule["access"]), section: path, matched: hit };
      }
      return { user: a.user ?? null, repo: a.repo ?? "", path: a.path, access: "", section: null, matched: [] };
    }
    case "authz_protect_preview": {
      const p = parseAuthz(a.baseText ?? live.authz);
      const target: string = a.target;
      const upsert = (path: string, rules: AuthzRule[]) => {
        const at = p.sections.findIndex((x) => x.path === path && x.repo === (a.repo ?? null));
        if (at >= 0) p.sections[at].rules = rules;
        else p.sections.push({ repo: a.repo ?? null, path, rules, line: 0 });
      };
      const restricted: string[] = a.restrictedGroups ?? [];
      upsert(target, [rule(`@${a.adminGroup}`, "rw"), ...restricted.map((g) => rule(`@${g}`, "r"))]);
      for (const w of (a.writable ?? []) as string[]) upsert(w.startsWith("/") ? w : `${target}/${w}`, restricted.map((g) => rule(`@${g}`, "rw")));
      const text = writeAuthz(p);
      return {
        text,
        preview: serverMock("authz_preview", { text }),
        side_effects: [
          `普通账号也改不了 ${target} 根目录上的任何属性，例如 svn:ignore、svn:externals。${(a.writable ?? []).length ? "以后在这个根目录新加的文件或目录，普通账号建不了，要管理员先加一条规则。" : ""}已经检出的工作副本不受影响，下次提交时生效。`,
        ],
      };
    }
    case "hook_status":
      return live.hook.installed && preCommitOff() ? { ...live.hook, installed: false, disabled: true } : live.hook;
    case "hook_preview":
      return { platform: "unix", files: mkHookFiles(a.config), existing_pre_commit: null, config: a.config } satisfies HookPreview;
    case "hook_install":
      return wait(900).then(() => {
        live.hookCfg = a.config;
        live.permFixed = false;
        live.hook = { ...hookStatus, installed: true, config: a.config, svnlook: "/opt/homebrew/bin/svnlook", files: mkHookFiles(a.config).map((f) => f.name), permission_issues: has("srv-hook-fail") ? ["opensvn-merge-guard.conf"] : [] };
        return live.hook;
      });
    case "hook_selftest":
      return wait(700).then(() => {
        const fail = has("srv-hook-fail") && !live.permFixed;
        const cases: HookSelftest["cases"] = [
          { name: "测试事务：普通账号把分支合并到 /trunk", user: "lin.zy", expected: "reject", actual: fail ? null : "reject", ok: !fail, detail: fail ? "合并检查：读不到 hooks/opensvn-merge-guard.conf（Permission denied）" : null },
          { name: "测试事务：管理员把分支合并到 /trunk", user: "zhou.mh", expected: "allow", actual: fail ? null : "allow", ok: !fail, detail: null },
          { name: "测试事务：普通账号的一般提交", user: "lin.zy", expected: "allow", actual: fail ? null : "allow", ok: !fail, detail: null },
        ];
        return { method: "svnmucc", ok: !fail, cases, notes: fail ? ["svn: E165001: Commit blocked by pre-commit hook (exit code 1) with output:", "opensvn-merge-guard.sh: cannot open opensvn-merge-guard.conf: Permission denied"] : [] } satisfies HookSelftest;
      });
    case "hook_fix_permissions":
      live.permFixed = true;
      live.hook = { ...live.hook, permission_issues: [] };
      return live.hook;
    case "hook_uninstall":
      live.hook = { ...hookStatus };
      return live.hook;
    case "backup_list":
      return live.backups.filter((b) => !a.repo || b.repo === a.repo);
    case "backup_create":
      return wait(has("srv-bak-running") ? 60_000 : 900).then(() => {
        if (has("srv-bak-failed")) {
          live.backups.unshift({ ...backups[0], id: stamp(new Date()), ok: false, size_bytes: 0, revision: null, how: "manual", time: unix(new Date()), error: `svnadmin: E000028: Can't write to file '${node.backup_dir}/${a.repo}/${stamp(new Date())}/db/revs/0/312': No space left on device` });
          throw err("other", "磁盘空间不足");
        }
        const e: BackupEntry = { ...backups[0], repo: a.repo, id: stamp(new Date()), how: "manual", time: unix(new Date()) };
        live.backups.unshift(e);
        return e;
      });
    case "backup_delete":
      live.backups = live.backups.filter((b) => !(b.repo === a.repo && b.id === a.id));
      return null;
    case "backup_restore":
      if (a.confirm !== a.repo) throw err("confirm_mismatch", "输入的仓库名和要恢复的不一致，没有恢复");
      return wait(800).then(() => ({ revision_before: 412, revision_after: 405, restarted: true }) satisfies BackupRestoreResult);
    default:
      return undefined;
  }
}
