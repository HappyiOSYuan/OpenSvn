// Demo data of 账号与权限 / 仓库检查 (scenarios srv-people*, srv-verify*): disabling accounts, one
// account's access, notes and repository checks. Other scenarios only get quiet empty answers.
import type { AdminRepo, Notes, RepoAccess, UsersOverview, VerifyResult, VerifyStatus } from "../api/types";

const scenario = (new URLSearchParams(window.location.search).get("scenario") ?? "").replace(/-(dark|small)$/, "");
const demo = /^srv-(people|verify)/.test(scenario);
const stress = scenario === "srv-people-stress";
const DAY = 86400;
const now = () => Math.floor(Date.now() / 1000);
const sleep = (ms: number) => new Promise((r) => window.setTimeout(r, ms));
const fail = (kind: string, message: string) => ({ kind, code: null, message });

const LONG = "enterprise-settlement-reconciliation-v2x";
const LONG_NOTE = "结算对账服务的第二代仓库，包含渠道费率对照表、清分规则、对账差异处理脚本和历史归档数据，改动前请先在群里和财务系统组确认影响范围，发布窗口固定在每周四晚上八点以后执行";

const baseNames = ["team-docs", "web-portal", "settle-sandbox", LONG, "kms-key-rotation", "audit-logs", "sandbox-mock-bank", "customer-help-center", "coupon-rules"];
const names = stress ? [...baseNames, ...Array.from({ length: 51 }, (_, i) => `data-pipeline-${String(i + 1).padStart(2, "0")}-nightly-export-jobs`)] : baseNames;
const youngest = (i: number) => (names[i] === "coupon-rules" ? 0 : 4812 - i * 37);
const repos: AdminRepo[] = names.map((name, i) => ({ name, path: `/Users/linzhiyuan/SvnRepos/${name}`, size_bytes: 86e6, youngest: youngest(i), last_date: "2026-12-18T09:12:00Z", last_author: "lin.zy", last_message: "更新渠道费率对照表", uuid: `9e4b2c71-5a08-4d3f-b61e-2c7a0f8d9${String(300 + i)}` }));

const account = (name: string, groups: string[], disabled = false) => ({ name, groups, disabled });
export const users = [
  account("zhou.mh", ["admins"]),
  account("gao.yuan", ["admins"]),
  account("lin.zy", ["dev"]),
  account("chen.sq", ["dev"]),
  account("xu.jn", ["dev"]),
  account("wang.lei", ["dev"], true),
  account("ci-build", ["ci"]),
];
const EIGHT = ["admins", "dev", "ci", "qa", "release-managers", "finance-readonly", "data-platform", "external-vendors"];
if (stress) {
  users[0].groups = EIGHT;
  for (let i = users.length; i < 200; i++) users.push(account(`contractor.${String(i).padStart(3, "0")}.settlement`, EIGHT.slice(0, i % 9), i % 11 === 0));
}
const notes: Notes = {
  users: demo ? { "zhou.mh": "运维负责人", "ci-build": "持续集成机器账号", "wang.lei": "外包合同 11 月到期" } : {},
  repos: demo ? { "team-docs": "团队文档与会议纪要", [LONG]: LONG_NOTE, "kms-key-rotation": "密钥轮换脚本" } : {},
  warning: null,
};
if (stress) for (const u of users) notes.users[u.name] = LONG_NOTE;

/** Groups made on the demo page itself. */
const made: { name: string; members: string[] }[] = [];

const overview = (): UsersOverview => ({
  users: users.map((u) => ({ ...u, groups: [...u.groups] })),
  groups: [...(stress ? EIGHT : ["admins", "dev", "ci"]).map((name) => ({ name, members: users.filter((u) => u.groups.includes(name)).map((u) => u.name) })), ...made.map((g) => ({ name: g.name, members: [...g.members] }))],
  passwd: { path: "/Users/linzhiyuan/SvnRepos/conf/passwd", exists: true, used_by: names },
  authz: { path: "/Users/linzhiyuan/SvnRepos/conf/authz", exists: true, used_by: names },
  plain_text_passwords: true,
});

/** srv-people-paths: `[/appleTree]` applies to three repositories; web-portal has the folder, coupon-rules cannot be read. */
const PATHS_DEMO = scenario === "srv-people-paths";
const APPLE_REPOS = ["web-portal", "settle-sandbox", "coupon-rules"];
function withApple(r: RepoAccess): RepoAccess {
  if (!PATHS_DEMO || !APPLE_REPOS.includes(r.repo)) return r;
  const apple = { path: "/appleTree", access: "" as const, own_section: false, source: { section_path: "/appleTree", scope: "global" as const, rules: [{ principal: "*", access: "" as const }] } };
  return { ...r, summary: "mixed", paths: [apple] };
}

function accessOf(user: string, repo: string): RepoAccess {
  const u = users.find((x) => x.name === user);
  const group = u?.groups[0] ?? "dev";
  const rule = (principal: string, access: "rw" | "r" | "") => ({ principal, access });
  const base = { repo, judged_by: "authz" as const, paths: [], auth_access: "write", anon_access: "none", authz_db: "../conf/authz", uses_passwd: true, sasl: false };
  const of = (access: "rw" | "r" | "", section_path: string, scope: "repo" | "global", principal: string): RepoAccess => ({ ...base, access, summary: access === "" ? "none" : access, source: { section_path, scope, rules: [rule(principal, access)] } });
  switch (repo) {
    case "team-docs":
      return {
        ...of("rw", "/", "global", `@${group}`),
        summary: "mixed",
        paths: [
          { path: "/trunk/finance", access: "r", own_section: true, source: { section_path: "/trunk/finance", scope: "repo", rules: [rule(user, "r")] } },
          { path: "/trunk/hr/salary-adjustment-records-2026", access: "", own_section: true, source: { section_path: "/trunk/hr/salary-adjustment-records-2026", scope: "repo", rules: [rule("*", "")] } },
        ],
      };
    case "settle-sandbox":
      return of("r", "/", "global", "*");
    case "audit-logs":
      return { ...base, access: "", summary: "none", source: null };
    case "kms-key-rotation":
      return { ...of("rw", "/", "repo", `@${group}`), sasl: true };
    case "sandbox-mock-bank":
      return { ...base, judged_by: "server_conf", access: "rw", summary: "rw", source: null, authz_db: null };
    case "customer-help-center":
      return { ...base, judged_by: "server_conf", access: "r", summary: "r", source: null, authz_db: null, anon_access: "read", auth_access: "read" };
    case LONG:
      return of("rw", "/", "repo", `@${group}`);
    default:
      return of(group === "admins" ? "rw" : "r", "/", "global", `@${group}`);
  }
}

// ---- checks ----
const broken = (revs: number[], total: number): VerifyResult => ({
  time: now() - DAY,
  ok: false,
  revisions: total,
  failed_revisions: revs,
  message: `svnadmin: E160004: Revision file (r${revs[0]}) checksum mismatch\nsvnadmin: E165005: Repository '/Users/linzhiyuan/SvnRepos/web-portal' failed to verify`,
  duration_secs: 210,
});
const fine = (total: number, daysAgo = 2): VerifyResult => ({ time: now() - daysAgo * DAY, ok: true, revisions: total, failed_revisions: [], message: "", duration_secs: 95 });
const stored: VerifyStatus = {
  running: [],
  repos: demo ? { "team-docs": fine(youngest(0)), "web-portal": broken([3918, 3920, 3921, 4001, 4002], youngest(1)), "kms-key-rotation": fine(youngest(4), 9) } : {},
  backups: {},
};
const running = new Map<string, { repo: string; id: string | null; revision: number; total: number; cancelled: boolean; started: number }>();

async function runCheck(repo: string, id: string | null, node: string, emit: (e: string, p: unknown) => unknown) {
  if (running.has(repo)) throw fail("server_busy", `仓库 ${repo} 正在检查，请等它完成`);
  const i = names.indexOf(repo);
  const total = i < 0 ? 4812 : youngest(i);
  const c = { repo, id, revision: 0, total, cancelled: false, started: now() };
  running.set(repo, c);
  const send = (phase: string) => emit("verify-progress", { node, repo, id, phase, revision: c.revision, total });
  try {
    await send("start");
    // `srv-verify-slow` stays running until it is cancelled.
    const slow = scenario === "srv-verify-slow";
    for (let step = 1; slow || step <= 8; step++) {
      await sleep(slow ? 250 : 120);
      if (c.cancelled) throw fail("cancelled", "已取消");
      c.revision = slow ? Math.min(total, step * 40 + 1000) : Math.round((total * step) / 8);
      await send("verify");
    }
    await send("done");
    const result = repo === "audit-logs" ? { ...broken([17, 18], total), time: now() } : { ...fine(total, 0) };
    if (id === null) stored.repos[repo] = result;
    else (stored.backups[repo] ??= {})[id] = result;
    return { repo, id, ...result, save_error: repo === "customer-help-center" ? "没有权限写入 conf/opensvn-verify.json" : null };
  } finally {
    running.delete(repo);
  }
}

/** The answer of a method, or `undefined` when this file does not handle it. */
export function peopleMock(cmd: string, a: Record<string, any>, emit: (e: string, p: unknown) => unknown): unknown {
  switch (cmd) {
    case "notes_get":
      return structuredClone(notes);
    case "note_set": {
      const map = a.kind === "user" ? notes.users : notes.repos;
      if (a.text) map[a.name] = a.text;
      else delete map[a.name];
      return structuredClone(notes);
    }
    case "verify_status":
      return { ...structuredClone(stored), running: [...running.values()].map((c) => ({ repo: c.repo, id: c.id, revision: c.revision, total: c.total, started: c.started, cancelling: c.cancelled })) };
    case "repo_verify":
      return runCheck(a.repo, null, a.node, emit);
    case "backup_verify":
      return runCheck(a.repo, a.id, a.node, emit);
    case "verify_cancel": {
      const c = running.get(a.repo);
      if (c) c.cancelled = true;
      return { cancelled: !!c };
    }
  }
  if (!demo || a.node !== "local") return undefined;
  switch (cmd) {
    case "repo_admin_list":
      return structuredClone(repos);
    case "users_list":
      if (scenario === "srv-people-loading") return new Promise(() => {});
      if (scenario === "srv-people-error") throw fail("other", "ssh: read /srv/svn/conf/passwd: permission denied (mode 0600, owner root)");
      return scenario === "srv-people-empty" ? { ...overview(), users: [] } : overview();
    case "users_group_add":
      made.push({ name: a.name, members: [] });
      return null;
    case "users_group_set_members": {
      const g = made.find((x) => x.name === a.name);
      if (g) g.members = [...a.members];
      return null;
    }
    case "user_access": {
      const u = users.find((x) => x.name === a.name);
      if (!u) throw fail("not_found", `没有用户 ${a.name}`);
      return { name: u.name, disabled: u.disabled, repos: names.map((r) => withApple(accessOf(u.name, r))) };
    }
    case "repo_admin_path_kinds":
      if (!PATHS_DEMO) return undefined;
      if (a.repo === "coupon-rules") throw fail("other", "svnlook: E000013: Permission denied");
      return (a.paths as string[]).map((path) => ({ path, kind: path === "/appleTree" && a.repo !== "web-portal" ? null : "dir" }));
    case "user_disable":
    case "user_enable": {
      const u = users.find((x) => x.name === a.name)!;
      if (cmd === "user_disable" && u.name === "zhou.mh")
        throw fail("authz_locked_out", `停用 zhou.mh 后，这些仓库没有任何启用的账号能写入 /：settle-sandbox、${LONG}。请先让别的账号对它有读写权限。`);
      u.disabled = cmd === "user_disable";
      return { name: u.name, disabled: u.disabled, sasl_repos: ["kms-key-rotation"] };
    }
  }
  return undefined;
}
