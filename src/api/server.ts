// Server management (PLAN P3). Every call names the node: `local`, or `ssh-xxxxxxxx` for a remote
// node reached over SSH. Passwords only ever appear in the result of usersAdd / usersResetPassword.
import { invoke, listen, type UnlistenFn } from "./bridge";
import { toCommandError } from "./svn";
import type {
  CommandError,
  CopyParams,
  CopyPreview,
  CopyResult,
  UserImportPreview,
  UserImportResult,
  AccountState,
  NoteKind,
  Notes,
  UserAccess,
  VerifyProgress,
  VerifyReport,
  VerifyStatus,
  AdminRepo,
  AdminRepoInfo,
  AdminRepoUrls,
  AdminPathKind, AdminTreeEntry,
  AuthzBackup,
  AuthzMoved,
  AuthzEffective,
  AuthzParsed,
  AuthzPreview,
  AuthzRuleEdit,
  AuthzSaveResult,
  AuthzSnapshot,
  BackupEntry,
  BackupProgress,
  CreatedCredential,
  DumpJob,
  DumpParams,
  DumpProgress,
  DumpResult,
  FilePlace,
  LoadCheck,
  LoadParams,
  ScheduleLastRun,
  SchedulePlan,
  SchedulePreview,
  ScheduleProgress,
  ScheduleStatus,
  HookBackup,
  HookChanged,
  HookCheck,
  HookConfig,
  HookContent,
  HookFilePreview,
  HookFiles, HooksReplaced,
  HookMessageConfig,
  HookMessageStatus,
  HookRulesConfig,
  HookRulesStatus,
  HookSaveResult,
  HookPreview,
  HookSelftest,
  HookStatus,
  ProtectBranchParams,
  ProtectBranchPreview,
  BackupRestoreResult,
  ScheduledBackupResult,
  ServerAutostart,
  ServerFirewall,
  RepoDeleteResult,
  ServerNode,
  ServerNodePatch,
  ServerStatus,
  SshAddResult,
  SshFingerprint,
  SshNodeDraft,
  SshProbeResult,
  ServerToolsReport,
  UsersOverview,
} from "./types";

type HostKeyHandler = (node: string | null, err: CommandError) => void;
let hostKeyHandler: HostKeyHandler | null = null;
/** Called with the node and the error when any call fails because the host key is unknown or changed (the store opens the fingerprint dialog). */
export function onHostKeyProblem(fn: HostKeyHandler | null) {
  hostKeyHandler = fn;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    const err = toCommandError(e);
    if (err.kind === "ssh_host_unknown" || err.kind === "ssh_host_changed") {
      const node = args && typeof args.node === "string" ? args.node : null;
      hostKeyHandler?.(node, err);
    }
    throw err;
  }
}

export const LOCAL_NODE = "local";

// ---- node, tools, svnserve ----
export const serverNodes = () => call<ServerNode[]>("server_nodes");
/** `secret`: a new key passphrase / password for a remote node (keychain only); an empty string clears it. */
export const serverNodeSet = (node: string, patch: ServerNodePatch, secret?: string) =>
  call<ServerNode>("server_node_set", secret === undefined ? { node, patch } : { node, patch, secret });
/** Checks a draft and saves the node only when all four steps pass. First time: `saved` false and step 1 has kind "ssh_host_unknown" with the fingerprint; call `serverNodeTrust`, then this again. */
export const serverNodeAdd = (draft: SshNodeDraft) => call<SshAddResult>("server_node_add", { ...draft });
/** Four steps (connect, auth, tools, root) of a draft or a saved node; stops at the first failure. Nothing is saved. */
export const serverNodeProbe = (target: { node: string } | SshNodeDraft) => call<SshProbeResult>("server_node_probe", { ...target });
/** Trust a host key (OpenSvn's own list, not ~/.ssh/known_hosts). Also how a changed key is accepted after the user confirmed it. */
export const serverNodeTrust = (host: string, sshPort: number, fingerprint: SshFingerprint) =>
  call<{ trusted: boolean }>("server_node_trust", { host, sshPort, algo: fingerprint.algo, sha256: fingerprint.sha256 });
/** Forgets the node and its keychain entry; the server is not touched. The local node is refused. */
export const serverNodeRemove = (node: string) => call<{ removed: boolean }>("server_node_remove", { node });
/** Rejects "tool_missing" only from the calls that need a tool; this one reports what is missing. */
export const serverTools = (refresh = false, node?: string) => call<ServerToolsReport>("server_tools", { refresh, node: node ?? null });
export const serverStatus = (node: string) => call<ServerStatus>("server_status", { node });
/** Rejects "port_in_use" or "external_svnserve" when the port is taken, "tool_missing" without svnserve. */
export const serverStart = (node: string) => call<ServerStatus>("server_start", { node });
/** Only the svnserve OpenSvn started; rejects "external_svnserve" for any other. */
export const serverStop = (node: string) => call<ServerStatus>("server_stop", { node });
/** Text and commands to start svnserve at login; nothing is executed. */
export const serverAutostart = (node: string) => call<ServerAutostart>("server_autostart", { node });
export const serverFirewall = (node: string) => call<ServerFirewall>("server_firewall", { node });

// ---- repositories ----
export const repoAdminList = (node: string) => call<AdminRepo[]>("repo_admin_list", { node });
export const repoAdminInfo = (node: string, name: string) => call<AdminRepoInfo>("repo_admin_info", { node, name });
/** "invalid_name" / "duplicate_name"; `standardLayout` makes trunk, branches and tags in r1. */
export const repoAdminCreate = (node: string, name: string, standardLayout = false) =>
  call<AdminRepo>("repo_admin_create", { node, name, standardLayout });
/** Local: moves the repository to the trash. Remote (no trash): `backupFirst` (default true) makes a hotcopy in the backup directory first. `confirm` must equal `name` ("confirm_mismatch"). */
export const repoAdminDelete = (node: string, name: string, confirm: string, backupFirst = true) =>
  call<RepoDeleteResult>("repo_admin_delete", { node, name, confirm, backupFirst });
/** The directories directly under `path` in HEAD (one level, no files); empty when the path does not exist. */
export const repoAdminTree = (node: string, repo: string, path = "/") => call<AdminTreeEntry[]>("repo_admin_tree", { node, repo, path });
/** What each path is in HEAD, in the order given; fails when the repository cannot be read. */
export const repoAdminPathKinds = (node: string, repo: string, paths: string[]) =>
  call<AdminPathKind[]>("repo_admin_path_kinds", { node, repo, paths });
/** Repository addresses for clients. Pass `local` + a username + the typed password to `svnCheckout`. */
export const repoAdminUrl = (node: string, name: string) => call<AdminRepoUrls>("repo_admin_url", { node, name });

// ---- users and groups ----
export const usersList = (node: string) => call<UsersOverview>("users_list", { node });
/** Without `password` a 16 character one is generated. The password is in this result only. */
export const usersAdd = (node: string, name: string, password?: string) =>
  call<CreatedCredential>("users_add", { node, name, password: password ?? null });
export const usersResetPassword = (node: string, name: string, password?: string) =>
  call<CreatedCredential>("users_reset_password", { node, name, password: password ?? null });
export const usersRemove = (node: string, name: string) => call<void>("users_remove", { node, name });
export const usersGroupAdd = (node: string, name: string) => call<void>("users_group_add", { node, name });
/** Rejects "in_use" while rules or other groups still name the group. */
export const usersGroupRemove = (node: string, name: string) => call<void>("users_group_remove", { node, name });
export const usersGroupSetMembers = (node: string, name: string, members: string[]) =>
  call<void>("users_group_set_members", { node, name, members });

// ---- accounts across repositories, notes ----
/** Rejects "authz_locked_out" when a repository would have no account left that can write. */
export const userDisable = (node: string, name: string) => call<AccountState>("user_disable", { node, name });
export const userEnable = (node: string, name: string) => call<AccountState>("user_enable", { node, name });
export const userAccess = (node: string, name: string) => call<UserAccess>("user_access", { node, name });
export const notesGet = (node: string) => call<Notes>("notes_get", { node });
/** An empty text removes the note. */
export const noteSet = (node: string, kind: NoteKind, name: string, text: string) => call<Notes>("note_set", { node, kind, name, text });

// ---- repository checks (svnadmin verify) ----
/** Resolves when the check is over; rejects "cancelled" or "server_busy". Progress comes as `verify-progress`. */
export const repoVerify = (node: string, repo: string) => call<VerifyReport>("repo_verify", { node, repo });
export const backupVerify = (node: string, repo: string, id: string) => call<VerifyReport>("backup_verify", { node, repo, id });
export const verifyCancel = (node: string, repo: string) => call<{ cancelled: boolean }>("verify_cancel", { node, repo });
export const verifyStatus = (node: string) => call<VerifyStatus>("verify_status", { node });
export const onVerifyProgress = (cb: (p: VerifyProgress) => void): Promise<UnlistenFn> => listen<VerifyProgress>("verify-progress", cb);

// ---- authz ----
export const authzGet = (node: string) => call<AuthzSnapshot>("authz_get", { node });
export const authzParse = (text: string) => call<AuthzParsed>("authz_parse", { text });
/** Diff and the checks of a save; writes nothing. */
export const authzPreview = (node: string, text: string, baseSha256?: string) =>
  call<AuthzPreview>("authz_preview", { node, text, baseSha256: baseSha256 ?? null });
/** Rejects "authz_invalid", "authz_locked_out" or "authz_changed"; the old file is backed up first. */
export const authzSave = (node: string, text: string, baseSha256?: string) =>
  call<AuthzSaveResult>("authz_save", { node, text, baseSha256: baseSha256 ?? null });
export const authzBackups = (node: string) => call<AuthzBackup[]>("authz_backups", { node });
export const authzBackupText = (node: string, id: string) => call<string>("authz_backup_text", { node, id });
export const authzRollback = (node: string, id: string, baseSha256?: string) =>
  call<AuthzSaveResult>("authz_rollback", { node, id, baseSha256: baseSha256 ?? null });
/** What `user` (omit for anonymous) may do at `path`; svn's rules. */
export const authzEffective = (node: string, path: string, user?: string, repo?: string) =>
  call<AuthzEffective>("authz_effective", { node, path, user: user ?? null, repo: repo ?? null });
/** The file text with the rule sections replaced / removed; comments and the rest are kept. Nothing is written. */
export const authzApplyEdits = (node: string, edits: AuthzRuleEdit[], baseText?: string) =>
  call<string>("authz_apply_edits", { node, edits, baseText: baseText ?? null });
/** `[/path]` becomes `[repo:/path]` in `text`; nothing is written. */
export const authzMoveToRepo = (text: string, repo: string, path: string) =>
  call<AuthzMoved>("authz_move_to_repo", { text, repo, path });
/** The protect-branch rules as new authz text with the review checks. Nothing is written. */
export const authzProtectPreview = (node: string, params: ProtectBranchParams) =>
  call<ProtectBranchPreview>("authz_protect_preview", { node, ...params });

// ---- merge guard hook ----
export const hookStatus = (node: string, repo: string) => call<HookStatus>("hook_status", { node, repo });
export const hookPreview = (node: string, repo: string, config: HookConfig) =>
  call<HookPreview>("hook_preview", { node, repo, config });
export const hookInstall = (node: string, repo: string, config: HookConfig) =>
  call<HookStatus>("hook_install", { node, repo, config });
export const hookSelftest = (node: string, repo: string) => call<HookSelftest>("hook_selftest", { node, repo });
/** Scripts to 755 and the config to 644 (it holds no passwords); returns the new status. */
export const hookFixPermissions = (node: string, repo: string) => call<HookStatus>("hook_fix_permissions", { node, repo });
export const hookUninstall = (node: string, repo: string) => call<HookStatus>("hook_uninstall", { node, repo });

// ---- hooks directory ----
export const hookFiles = (node: string, repo: string) => call<HookFiles>("hook_files", { node, repo });
export const hookFileRead = (node: string, repo: string, name: string) => call<HookContent>("hook_file_read", { node, repo, name });
export const hookFileCheck = (node: string, repo: string, name: string, content: string) => call<HookCheck>("hook_file_check", { node, repo, name, content });
export const hookFilePreview = (node: string, repo: string, name: string, content: string) => call<HookFilePreview>("hook_file_preview", { node, repo, name, content });
/** `baseSha256` null: the file must not exist yet. Rejects "authz_changed" when it changed since it was read. */
export const hookFileSave = (node: string, repo: string, name: string, content: string, baseSha256: string | null) =>
  call<HookSaveResult>("hook_file_save", { node, repo, name, content, baseSha256 });
export const hookFileBackups = (node: string, repo: string, name: string) => call<HookBackup[]>("hook_file_backups", { node, repo, name });
export const hookFileRestore = (node: string, repo: string, name: string, id: string) => call<HookContent>("hook_file_restore", { node, repo, name, id });
export const hookEnable = (node: string, repo: string, name: string) => call<HookFiles>("hook_enable", { node, repo, name });
export const hookDefaultScript = (node: string, hook: string) => call<string>("hook_default_script", { node, hook });
export const hookUseDefaults = (node: string, repo: string) => call<HooksReplaced>("hook_use_defaults", { node, repo });
export const serverHookLocate = (url: string, script: string) => call<string | null>("server_hook_locate", { url, script });
export const hookDisable = (node: string, repo: string, name: string) => call<HookFiles>("hook_disable", { node, repo, name });
// ---- commit rules (pre-commit) and success message (post-commit) ----
export const hookRulesGet = (node: string, repo: string) => call<HookRulesStatus>("hook_rules_get", { node, repo });
export const hookRulesSave = (node: string, repo: string, config: HookRulesConfig, confirmOverwrite = false) =>
  call<HookChanged<HookRulesStatus>>("hook_rules_save", { node, repo, config, confirmOverwrite });
export const hookRulesRemove = (node: string, repo: string, confirmOverwrite = false) =>
  call<HookChanged<HookRulesStatus>>("hook_rules_remove", { node, repo, confirmOverwrite });
export const hookMessageGet = (node: string, repo: string) => call<HookMessageStatus>("hook_message_get", { node, repo });
export const hookMessageSave = (node: string, repo: string, config: HookMessageConfig, confirmOverwrite = false) =>
  call<HookChanged<HookMessageStatus>>("hook_message_save", { node, repo, config, confirmOverwrite });
export const hookMessageRemove = (node: string, repo: string, confirmOverwrite = false) =>
  call<HookChanged<HookMessageStatus>>("hook_message_remove", { node, repo, confirmOverwrite });

// ---- backups ----
export const backupList = (node: string, repo?: string) => call<BackupEntry[]>("backup_list", { node, repo: repo ?? null });
/** Progress arrives as `svn-progress` events with op "backup" (see onBackupProgress). */
export const backupCreate = (node: string, repo: string) => call<BackupEntry>("backup_create", { node, repo });
export const backupDelete = (node: string, repo: string, id: string) => call<void>("backup_delete", { node, repo, id });
/** Dangerous. `confirm` must equal `repo`; rejects "server_busy" while an svnserve OpenSvn did not start is running. */
export const backupRestore = (node: string, repo: string, id: string, confirm: string) =>
  call<BackupRestoreResult>("backup_restore", { node, repo, id, confirm });

// ---- events ----
/** Progress of a backup or restore (the other `svn-progress` ops are ignored). */
export const onBackupProgress = (cb: (p: BackupProgress) => void): Promise<UnlistenFn> =>
  listen<BackupProgress>("svn-progress", (p) => {
    if (p.op === "backup" || p.op === "restore") cb(p);
  });
export const onScheduledBackup = (cb: (r: ScheduledBackupResult) => void): Promise<UnlistenFn> =>
  listen<ScheduledBackupResult>("server-backup", cb);

// ---- scheduled backup on the server (SSH nodes) ----
export const scheduleGet = (node: string) => call<ScheduleStatus>("server_schedule_get", { node });
export const schedulePreview = (node: string, plan: SchedulePlan) => call<SchedulePreview>("server_schedule_preview", { node, ...plan });
export const scheduleSave = (node: string, plan: SchedulePlan) => call<ScheduleStatus>("server_schedule_save", { node, ...plan });
export const scheduleRemove = (node: string) => call<ScheduleStatus>("server_schedule_remove", { node });
/** Resolves when the run is over. Progress comes as `schedule-progress`. */
export const scheduleRun = (node: string) => call<ScheduleLastRun | null>("server_schedule_run", { node });
export const scheduleCancel = (node: string) => call<{ cancelled: boolean }>("server_schedule_cancel", { node });
export const scheduleLog = (node: string) => call<string>("server_schedule_log", { node });
export const onScheduleProgress = (cb: (p: ScheduleProgress) => void): Promise<UnlistenFn> => listen<ScheduleProgress>("schedule-progress", cb);

// ---- repository export / import ----
export const repoDump = (node: string, params: DumpParams) => call<DumpResult>("repo_dump", { node, ...params });
export const repoLoad = (node: string, params: LoadParams) => call<AdminRepo>("repo_load", { node, ...params });
export const repoLoadCheck = (node: string, source: FilePlace, path: string) => call<LoadCheck>("repo_load_check", { node, source, path });
export const dumpStatus = (node: string) => call<{ jobs: DumpJob[] }>("dump_status", { node });
export const dumpCancel = (node: string, repo: string) => call<{ cancelled: boolean }>("dump_cancel", { node, repo });
export const onDumpProgress = (cb: (p: DumpProgress) => void): Promise<UnlistenFn> => listen<DumpProgress>("dump-progress", cb);

// ---------- 2.9：批量导入账号、复制权限 ----------
export const usersImportPreview = (node: string, text: string) => call<UserImportPreview>("users_import_preview", { node, text });
export const usersImportApply = (args: { node: string; text: string; passwdSha256: string; authzSha256: string; existing: "skip" | "add"; skipInvalid: boolean }) =>
  call<UserImportResult>("users_import_apply", { ...args });
export const authzCopyPreview = (p: CopyParams) => call<CopyPreview>("authz_copy_preview", { ...p });
export const authzCopyApply = (p: CopyParams & { baseSha256: string; confirmClear: boolean }) => call<CopyResult>("authz_copy_apply", { ...p });
