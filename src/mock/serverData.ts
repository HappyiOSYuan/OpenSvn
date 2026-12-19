// Demo data for server management (npm run dev:mock). Names, users and numbers follow
// DesignMockups/server/srv-data.js; nothing here reaches a real server.
import type {
  AdminRepo,
  AuthzPreview,
  AuthzSaveResult,
  BackupRestoreResult,
  CreatedCredential,
  AdminRepoInfo,
  AuthzBackup,
  AuthzParsed,
  AuthzRule,
  AuthzSection,
  BackupEntry,
  CommandError,
  HookConfig,
  HookStatus,
  ServerNode,
  ServerStatus,
  ServerToolsReport,
  UsersOverview,
} from "../api/types";

const ROOT = "/Users/linzhiyuan/SvnRepos";

export const node: ServerNode = {
  id: "local",
  kind: "local",
  name: "这台电脑",
  root: ROOT,
  port: 3690,
  backup_dir: "/Users/linzhiyuan/SvnBackups",
  schedule: { enabled: true, time: "12:30", keep: 7, last_run: "2026-12-19" },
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
  started_at: 1_766_150_000,
  uptime_secs: 8040,
  local_url: "svn://127.0.0.1",
  lan_urls: ["svn://192.168.1.23"],
  lan_addresses: ["192.168.1.23"],
};

export const repos: AdminRepo[] = [
  { name: "team-docs", path: `${ROOT}/team-docs`, size_bytes: 86e6, youngest: 412, last_date: "2026-12-19T03:20:00Z", last_author: "lin.zy", last_message: "补充对账差异处理流程的截图", uuid: "6f1c2a90-3b7e-4d55-9c1a-2e8f4b7d0c13" },
  { name: "settle-sandbox", path: `${ROOT}/settle-sandbox`, size_bytes: 214e6, youngest: 1093, last_date: "2026-12-18T10:02:00Z", last_author: "lin.zy", last_message: "试验阶梯费率的新算法", uuid: "a83d5e12-90c4-4f1b-b6e2-7c4d1a9f5e08" },
  { name: "design-assets", path: `${ROOT}/design-assets`, size_bytes: 2.4e9, youngest: 287, last_date: "2026-12-16T07:44:00Z", last_author: "xu.jn", last_message: "结算单模板 v3 设计稿", uuid: "0c9b7f34-1d2e-4a6b-8f50-3e1c9d7a2b64" },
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
    { name: "zhou.mh", groups: ["admins"] },
    { name: "gao.yuan", groups: ["admins"] },
    { name: "lin.zy", groups: ["dev"] },
    { name: "chen.sq", groups: ["dev"] },
    { name: "xu.jn", groups: ["dev"] },
    { name: "wang.lei", groups: ["dev"] },
    { name: "ci-build", groups: ["ci"] },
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

export const authzBackups: AuthzBackup[] = [
  { id: "authz.bak-20261219-153204", time: 1_766_187_524, size_bytes: 214 },
  { id: "authz.bak-20261219-100512", time: 1_766_167_512, size_bytes: 198 },
  { id: "authz.bak-20261216-174820", time: 1_765_878_500, size_bytes: 180 },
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
};

export const backups: BackupEntry[] = [
  { repo: "team-docs", id: "20261219-090000", path: "/Users/linzhiyuan/SvnBackups/team-docs/20261219-090000", time: 1_766_163_600, size_bytes: 86e6, revision: 412, how: "scheduled", ok: true, error: null },
  { repo: "team-docs", id: "20261218-090000", path: "/Users/linzhiyuan/SvnBackups/team-docs/20261218-090000", time: 1_766_077_200, size_bytes: 85e6, revision: 405, how: "scheduled", ok: true, error: null },
  { repo: "team-docs", id: "20261217-164000", path: "/Users/linzhiyuan/SvnBackups/team-docs/20261217-164000", time: 1_766_047_200, size_bytes: 85e6, revision: 399, how: "manual", ok: true, error: null },
  { repo: "team-docs", id: "20261217-090000", path: "/Users/linzhiyuan/SvnBackups/team-docs/20261217-090000", time: 1_765_990_800, size_bytes: 0, revision: null, how: "scheduled", ok: false, error: "磁盘空间不足" },
];

export function err(kind: CommandError["kind"], message: string): CommandError {
  return { kind, code: null, message };
}

/** A fresh strong-looking password for demo "create user" results. */
export const demoPassword = "Kp7ruXe29qLm4Tzc";

const DEMO_SHA = "7d1c0f5e9a3b4c2d8e6f0a1b3c5d7e9f1a2b4c6d8e0f1a3b5c7d9e1f2a4b6c8d";

/** Mutable demo state: svnserve runs until the demo stops it. */
const live = { status: { ...status }, hook: { ...hookStatus } };

/** The demo answer of a server-management method, or `undefined` when it is not one. */
export function serverMock(cmd: string, a: Record<string, any>): unknown {
  switch (cmd) {
    case "server_nodes":
      return [node];
    case "server_node_set":
      return { ...node, ...a.patch, schedule: { ...node.schedule, ...(a.patch?.schedule ?? {}) } };
    case "server_tools":
      return tools;
    case "server_status":
      return live.status;
    case "server_start":
      live.status = { ...status, state: "running" };
      return live.status;
    case "server_stop":
      live.status = { ...status, state: "stopped", pid: null, started_at: null, uptime_secs: null };
      return live.status;
    case "server_autostart":
      return {
        platform: "macos",
        plist_text: "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\">\n<dict>\n  <key>Label</key>\n  <string>com.opensvn.svnserve</string>\n</dict>\n</plist>\n",
        plist_path: "/Users/linzhiyuan/Library/LaunchAgents/com.opensvn.svnserve.plist",
        install_commands: ["launchctl bootstrap gui/501 '/Users/linzhiyuan/Library/LaunchAgents/com.opensvn.svnserve.plist'"],
        remove_commands: ["launchctl bootout gui/501/com.opensvn.svnserve"],
        note: "登录后自动运行，不需要管理员密码。",
      };
    case "server_firewall":
      return {
        platform: "macos",
        settings_url: "x-apple.systempreferences:com.apple.preference.security?Firewall",
        install_commands: [],
        remove_commands: [],
        note: "打开「系统设置 > 网络 > 防火墙」。",
      };
    case "repo_admin_list":
      return repos;
    case "repo_admin_info":
      return repoInfo(a.name);
    case "repo_admin_create":
      return { ...repos[0], name: a.name, youngest: a.standardLayout ? 1 : 0, last_author: null, last_message: null, last_date: null };
    case "repo_admin_delete":
      if (a.confirm !== a.name) throw err("confirm_mismatch", "输入的仓库名和要删除的不一致，没有删除");
      return null;
    case "repo_admin_url":
      return { local: `svn://127.0.0.1/${a.name}`, lan: [`svn://192.168.1.23/${a.name}`] };
    case "users_list":
      return users;
    case "users_add":
    case "users_reset_password":
      return { name: a.name, password: a.password ?? demoPassword } satisfies CreatedCredential;
    case "users_remove":
    case "users_group_add":
    case "users_group_remove":
    case "users_group_set_members":
      return null;
    case "authz_get":
      return { path: users.authz.path, exists: true, text: authzText, sha256: DEMO_SHA, parsed: authzParsed, shared_by: users.authz.used_by };
    case "authz_parse":
      return authzParsed;
    case "authz_preview":
      return {
        changed: a.text !== authzText,
        diff: "",
        errors: [],
        validate_output: null,
        valid: true,
        locked_out: false,
        changed_since_read: false,
        current_sha256: DEMO_SHA,
        new_sha256: DEMO_SHA,
        parsed: authzParsed,
      } satisfies AuthzPreview;
    case "authz_save":
    case "authz_rollback":
      return { sha256: DEMO_SHA, backup: authzBackups[0].id } satisfies AuthzSaveResult;
    case "authz_backups":
      return authzBackups;
    case "authz_backup_text":
      return authzText;
    case "authz_effective":
      return { user: a.user ?? null, repo: a.repo ?? "", path: a.path, access: "rw", section: "/trunk", matched: [rule("@dev", "rw")] };
    case "authz_apply_edits":
      return authzText;
    case "authz_protect_preview":
      return {
        text: authzText,
        preview: serverMock("authz_preview", { text: authzText }),
        side_effects: ["普通账号也改不了目标目录根上的任何属性，例如 svn:ignore、svn:externals。"],
      };
    case "hook_status":
      return live.hook;
    case "hook_preview":
      return { platform: "unix", files: [], existing_pre_commit: null, config: a.config };
    case "hook_install":
      live.hook = { ...hookStatus, installed: true, config: a.config, files: ["opensvn-merge-guard.sh", "opensvn-merge-guard.conf", "pre-commit"] };
      return live.hook;
    case "hook_selftest":
      return { method: "svnmucc", ok: true, cases: [], notes: [] };
    case "hook_uninstall":
      live.hook = { ...hookStatus };
      return live.hook;
    case "backup_list":
      return backups.filter((b) => !a.repo || b.repo === a.repo);
    case "backup_create":
      return { ...backups[0], id: "20261219-153900", how: "manual" };
    case "backup_delete":
      return null;
    case "backup_restore":
      if (a.confirm !== a.repo) throw err("confirm_mismatch", "输入的仓库名和要恢复的不一致，没有恢复");
      return { revision_before: 412, revision_after: 405, restarted: true } satisfies BackupRestoreResult;
    default:
      return undefined;
  }
}
