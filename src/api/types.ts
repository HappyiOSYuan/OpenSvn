// Shared TS types for backend commands. Error shape: { kind, code, message, realm?, cert? }.

export type ErrorKind =
  | "locked"
  | "out_of_date"
  | "auth_required"
  | "cert_untrusted"
  | "not_working_copy"
  | "conflict"
  | "empty_output"
  | "timeout"
  | "not_found"
  | "binary"
  | "dest_not_empty"
  | "cancelled"
  /** The local snapshot could not be written, so the operation was not run; retry with skip_snapshot. */
  | "snapshot_failed"
  /** Unresolved conflicts block the operation (undo update). */
  | "has_conflicts"
  /** A change group, branch or tag with this name already exists. */
  | "duplicate_name"
  /** A branch or tag name that is empty or has forbidden characters (space and \\ : * ? " < > |). */
  | "invalid_name"
  /** Local changes block a merge. */
  | "not_clean"
  /** A mixed-revision working copy blocks a merge. */
  | "mixed_revisions"
  /** The server's authorization (authz) refused the commit. */
  | "authz_denied"
  /** A server pre-commit hook refused the commit; the hook's text is in `hook_output`. */
  | "hook_rejected"
  /** Server management: svnadmin / svnserve / svnlook not found on the node. */
  | "tool_missing"
  /** Server management: the port is held by something that is not svnserve. */
  | "port_in_use"
  /** Server management: an svnserve OpenSvn did not start answers on the port. */
  | "external_svnserve"
  /** Server management: stop svnserve (or wait for the running backup / restore) first. */
  | "server_busy"
  | "load_prop_invalid"
  /** Server management: the confirmation name does not match. */
  | "confirm_mismatch"
  /** Server management: the authz text has errors (the message lists them). */
  | "authz_invalid"
  /** Server management: saving would leave nobody able to write anything. */
  | "authz_locked_out"
  /** Server management: the authz file changed on the server after it was read. */
  | "authz_changed"
  /** Server management: the group is still used by rules or other groups. */
  | "in_use"
  /** Remote node: the SSH server cannot be reached (refused, unreachable, no answer in 10 seconds); `message` has the reason. */
  | "ssh_unreachable"
  /** Remote node: first connection, the host key is not trusted yet; see `fingerprint`. */
  | "ssh_host_unknown"
  /** Remote node: the host key differs from the trusted one; see `old_fingerprint` and `fingerprint`. No login was tried. */
  | "ssh_host_changed"
  /** Remote node: the key, key passphrase or password was refused. */
  | "ssh_auth_failed"
  /** Remote node: no permission on a file or directory; `path` and `fix_command` (run by the user, never by OpenSvn). */
  | "remote_permission"
  /** Remote node: svnserve is managed on the server itself (start, stop, autostart, firewall are refused). */
  | "remote_managed"
  /** Files: the item is locked in the repository by someone else; see `owner`, `comment`, `target`. */
  | "locked_by_other"
  /** Files: the lock token is not valid any more (broken, stolen, or never existed). */
  | "lock_lost"
  /** Files: deleting would throw away local changes or untracked files; `items` lists them. Ask, then repeat with `force`. */
  | "needs_force"
  /** Files: the name is only covered by a wildcard line of svn:ignore; `patterns` has the lines. */
  | "pattern_match"
  /** Files: the move or rename target already exists; `target` is it. */
  | "target_exists"
  /** Files: a property value svn or OpenSvn does not accept. */
  | "invalid_value"
  /** Revert commits: a revision is newer than the working copy (not updated yet). */
  | "not_in_working_copy"
  /** Relocate: the new address is another repository (different UUID). */
  | "uuid_mismatch"
  /** Diff tools: the file changed after the diff was shown; read the diff again. */
  | "stale_diff"
  /** Patches: `svn patch` could not apply the patch (or the one change) asked for. */
  | "patch_failed"
  /** External tools: the tool is not chosen, not installed, or its program is gone. */
  | "tool_not_found"
  /** Checkout depth: the directory has local changes (`items`), so it cannot be excluded from the working copy. */
  | "has_local_changes"
  /** The working copy was made by an older svn: `svnUpgrade` first. See `wc_format`, `expected_format`, `wc_svn_version`, `svn_version`. */
  | "wc_too_old"
  /** The working copy was made by a newer svn than the local one. See `wc_format`, `expected_format`, `svn_version`. */
  | "wc_too_new"
  /** https: the server asks for a client certificate (`server`). */
  | "client_cert_required"
  /** https: the server refused the client certificate (`server`, `reject_reason`, `cert_expired`). */
  | "client_cert_rejected"
  /** The PKCS#12 file did not open with this passphrase. */
  | "cert_bad_passphrase"
  /** The certificate file holds no private key. */
  | "cert_no_key"
  /** svn+ssh: no private key on this computer (and ssh-agent holds none). */
  | "ssh_no_key"
  /** svn+ssh: the private key has a passphrase and ssh-agent does not hold it. */
  | "ssh_key_locked"
  | "other";

/** A host key as OpenSSH shows it: `algo` is `ED25519`, `RSA`, `ECDSA`; `sha256` is base64 without padding (no `SHA256:` prefix). */
export interface SshFingerprint {
  algo: string;
  sha256: string;
}

export interface CertInfo {
  host: string;
  /** 颁发给：证书上的名称（CN），读不到时为空。 */
  subject?: string;
  fingerprint: string;
  /** 指纹算法，`SHA-1` / `SHA-256`；读不到时为空。 */
  fingerprint_algo?: string;
  valid_from: string;
  valid_until: string;
  issuer: string;
  failures: string[];
}

export interface CommandError {
  kind: ErrorKind;
  code: string | null;
  message: string;
  realm?: string | null;
  cert?: CertInfo | null;
  /** hook_rejected only: what the hook printed, as it is (svn's own prefix lines removed). */
  hook_output?: string | null;
  /** hook_rejected only: the hook svn named (start-commit, pre-commit, pre-lock …). */
  hook_name?: string | null;
  /** hook_rejected only: the hook script itself is broken (a program it calls is missing). */
  hook_fault?: HookFault | null;
  /** An interrupted switch / merge: the snapshot to undo it with. */
  snapshot_id?: string | null;
  /** ssh_host_unknown / ssh_host_changed: the key the server presented now. */
  fingerprint?: SshFingerprint | null;
  /** ssh_host_changed: the key that was trusted before. */
  old_fingerprint?: SshFingerprint | null;
  /** tool_missing / remote_permission / server_busy on a remote node: a command for the user to run by hand. */
  fix_command?: string | null;
  fix_note?: string | null;
  /** remote_permission: the remote file or directory. */
  path?: string | null;
  /** locked_by_other: who holds the lock. */
  owner?: string | null;
  /** locked_by_other: the lock comment, when the server told. */
  comment?: string | null;
  /** File operations: the path (relative to the working copy) the error is about. */
  target?: string | null;
  /** needs_force: what a forced delete would lose. */
  items?: ForceItem[];
  /** pattern_match: the svn:ignore lines that match the name. */
  patterns?: string[];
}

export interface ForceItem {
  path: string;
  /** `modified`, `added`, `replaced`, `conflicted`, `unversioned` or `props`. */
  status: string;
}

export interface Credentials {
  username: string;
  password: string;
  remember: boolean;
}

export type SvnSource = "custom" | "bundled" | "known_path" | "login_shell" | "path";

export interface InstallHint {
  method: "brew" | "homebrew_missing" | "linux_command" | "windows_tortoise" | "manual";
  command: string | null;
  url: string | null;
  note: string;
}

export type SvnDetection =
  | { kind: "found"; path: string; version: string; source: SvnSource }
  | { kind: "too_old"; path: string; version: string }
  | {
      kind: "not_found";
      os: string;
      has_brew: boolean;
      brew_path: string | null;
      linux_distro: string | null;
      install_hint: InstallHint;
    };

export interface SvnStatus {
  path: string;
  status: string;
  status_code: string;
  prop_status: string;
  locked: boolean;
  history: boolean;
  switched: boolean;
  changelist: string | null;
  /** Helper files svn left next to a conflicted item (.mine / .rN / .prej). */
  conflict_files: string[];
  /** Primary kind of conflict (tree, then text, then property); null / absent when not conflicted. */
  conflict_kind?: ConflictStatusKind | null;
  /** Every kind of conflict on the item, primary first. */
  conflict_kinds?: ConflictStatusKind[];
  /** Size in bytes of an untracked or added file; absent for directories and other items. */
  size?: number;
  /** Read from the file system; absent when the path does not exist. */
  kind?: "file" | "dir";
  /** An added item svn knows as the target of a move: where it came from (relative to the working copy). */
  moved_from?: string | null;
  /** A deleted item svn knows as the source of a move: where it went. */
  moved_to?: string | null;
}

export type ConflictStatusKind = "text" | "property" | "tree";

// ---- conflicts ----
/** `binary` = a text-conflicted item whose file has no conflict markers or holds binary data. */
export type ConflictKind = "text" | "binary" | "property" | "tree";

export interface ConflictBlock {
  index: number;
  /** Line (from 1) of the `<<<<<<<` marker in the current file. */
  start_line: number;
  /** Line (from 1) of the `>>>>>>>` marker. */
  end_line: number;
  mine: string[];
  /** null when svn wrote no base section. */
  base: string[] | null;
  theirs: string[];
  /** Up to 3 lines before / after the block, never reaching into a neighbouring block. */
  before: string[];
  after: string[];
}

export interface PropConflict {
  name: string;
  mine: string | null;
  base: string | null;
  theirs: string | null;
}

export interface TreeConflict {
  /** svn's reason: edit, delete, missing, obstruction, add, moved-away ... */
  reason: string;
  /** svn's action: edit, delete, add, replace ... */
  action: string;
  /** "file" | "dir" */
  victim_kind: string;
  /** "file" | "dir" | "none" (the incoming change deletes it) */
  incoming_kind: string;
  /** The English sentence `svn status` prints; empty when svn gave none. */
  description: string;
}

export interface ConflictDetail {
  kind: ConflictKind;
  /** Every kind found on the item, primary first. */
  kinds: ConflictKind[];
  /** "update" | "switch" | "merge" (empty when svn did not say). */
  operation: string;
  left_revision: number | null;
  right_revision: number | null;
  /** Text only: blocks can be resolved one by one (UTF-8 text, intact markers). */
  editable: boolean;
  /** SHA-256 of the file as read; pass it to svnResolveBlocks. Empty for tree / property only. */
  fingerprint: string;
  line_ending: "lf" | "crlf";
  blocks: ConflictBlock[];
  props: PropConflict[];
  tree: TreeConflict | null;
  /** Tree conflict: local edit vs incoming delete, so "accept the delete" is possible. */
  can_accept_delete: boolean;
  /** A directory (property conflicts on one). */
  is_dir: boolean;
  /** Bytes of the local version (`.mine`, or the file itself for a binary); null when unknown. */
  mine_size: number | null;
  /** Bytes of the server's version (`.rNEW`); null when unknown. */
  theirs_size: number | null;
}

export type BlockChoiceKind = "mine" | "theirs" | "both" | "manual";

export interface BlockChoice {
  index: number;
  choice: BlockChoiceKind;
  /** Required for "manual": the replacement text, lines separated by \n. */
  text?: string;
}

export type ResolveAccept = "working" | "base" | "mine-full" | "theirs-full" | "mine-conflict" | "theirs-conflict";

/**
 * keep: mark resolved as it stands. accept_delete (local edit / incoming delete), restore
 * (local delete / incoming edit) and use_theirs (both added the same name) go with their reasons.
 */
export type TreeChoice = "keep" | "accept_delete" | "restore" | "use_theirs";

export interface TreeResolveResult {
  /** Whether a copy of the local item was moved to the system trash. */
  trashed: boolean;
  /** The snapshot saved before the item was replaced; null when nothing was stored. */
  snapshot_id?: string | null;
}

/** Result of the operations that save a snapshot first (revert, delete untracked, resolve blocks). */
export interface SnapshotRef {
  snapshot_id: string | null;
}

/** svnResolve reports the same: with theirs-full / base the local version goes to the trash first. */
export type ResolveResult = TreeResolveResult;

export interface SvnInfo {
  path: string;
  url: string;
  repository_root: string;
  revision: number;
  node_kind: string;
  schedule: string;
  /** The repository UUID (empty when svn did not report it). */
  uuid?: string;
  /** OpenSvn's own note "stay at rN" (set by svnUpdate with a revision); null when none or no longer true. */
  pinned_revision?: number | null;
}

export interface DiffLine {
  kind: "ctx" | "del" | "add";
  old_no: number | null;
  new_no: number | null;
  text: string;
  /** The line ended with CR LF (the CR is not in `text`). Absent means LF. */
  cr?: boolean;
}
export interface Hunk {
  header: string;
  old_start: number;
  old_len: number;
  new_start: number;
  new_len: number;
  lines: DiffLine[];
}
export interface PropChange {
  name: string;
  action: "added" | "modified" | "deleted";
  old: string | null;
  new: string | null;
}
export interface DiffFile {
  path: string;
  binary: boolean;
  too_large: number | null;
  added: number;
  removed: number;
  hunks: Hunk[];
  props: PropChange[];
  /** 二进制文件：工作副本里的大小；看某个版本的差异时是那个版本里的大小。 */
  size?: number | null;
  /** 二进制文件、看某个版本的差异时：这个版本之前的大小。 */
  base_size?: number | null;
}
export interface DiffStat {
  path: string;
  added: number;
  removed: number;
}

export interface UpdateResult {
  revision: number;
  changed: number;
  conflicts: string[];
  /** The update snapshot (files with local changes, for "undo update"); null when skipped or nothing changed. */
  snapshot_id?: string | null;
  /** svnUpdate with a revision older than the newest: the revision the working copy is told to stay at; else null. */
  pinned_revision?: number | null;
}
export interface IncomingCount {
  base: number;
  head: number;
  count: number;
  /** Files an update would change; missing from an older cache. */
  files?: number;
  /** Files changed on the server and locally (from the same check). */
  both_changed?: number;
}
export interface CommitResult {
  revision: number;
  /** Committing a change group: files with changes still in it afterwards. */
  changelist_remaining?: number;
  server_message?: string;
  post_commit_warning?: string;
}

export interface WorkspaceEntry {
  path: string;
  name: string;
  added_at: number;
  /** The folder is not there any more. */
  missing?: boolean;
  url: string | null;
  revision: number | null;
  branch: string | null;
  error: CommandError | null;
}

export interface SvnLogPath {
  path: string;
  action: string;
  /** "file" | "dir" | "" (empty when svn does not say). */
  kind?: string;
  /** 这个路径是从哪里复制来的（创建分支或标签、复制 / 移动）。 */
  copyfrom_path?: string;
  copyfrom_rev?: number;
}
export interface SvnLogEntry {
  revision: number;
  author: string;
  date: string;
  message: string;
  changed_paths: SvnLogPath[];
}
/** 一条提交说明历史；老数据没有版本号和时间。 */
export interface MessageEntry {
  message: string;
  revision?: number | null;
  date?: string | null;
}
export interface RevisionFile {
  path: string;
  action: string;
  kind: string;
}
export interface BlameLine {
  line: number;
  /** null for lines changed locally (not yet committed). */
  revision: number | null;
  author: string | null;
  date: string | null;
  text: string;
}

export type ThemeMode = "system" | "light" | "dark";
export interface AppSettings {
  theme: ThemeMode;
  svn_path: string | null;
  /** How long local snapshots are kept. */
  snapshot_retention_days: 7 | 14 | 30;
  /** Space limit of one working copy's snapshots, in MB. */
  snapshot_quota_mb: 200 | 500 | 1024;
  /** Watch working copies for file changes and re-check only the changed files. */
  auto_refresh: boolean;
}

/** The last full status kept on disk (at most 24 hours old). */
export interface FastStatus {
  items: SvnStatus[];
  /** Paths asked about; one not in `items` is clean. */
  queried: string[];
}

export interface CachedStatus {
  items: SvnStatus[];
  /** Unix time in milliseconds. */
  saved_at: number;
}

/** Event `wc-status-delta`: what changed in a watched working copy. `full`: `upsert` is the whole table. */
export interface WcStatusDelta {
  path: string;
  upsert: SvnStatus[];
  remove: string[];
  full: boolean;
}
export interface AppInfo {
  version: string;
  svn: SvnDetection;
  platform: "macos" | "windows" | "linux";
  /** Window has a system material (macOS vibrancy / Windows 11 Mica); false → solid sidebar. */
  vibrancy: boolean;
}

export interface InstallLogLine {
  stream: "stdout" | "stderr";
  line: string;
}
export interface SvnProgress {
  op: string;
  line: string;
  files_done?: number;
  /** Commit only: "prepare" (listing files) / "transmit" (uploading content) / "finalize". */
  phase?: "prepare" | "transmit" | "finalize";
  /** Commit only: number of steps in the current phase. */
  files_total?: number;
}

/** One file or folder in a transfer plan. `path` is relative to the working copy root, forward slashes. */
export interface TransferPlanFile {
  path: string;
  action: "add" | "modify" | "delete" | "replace";
  /** Commit only: the content looks binary. */
  bin?: boolean;
  /** Bytes of content; null for folders, deletions, property-only changes and unknown sizes. */
  size: number | null;
  dir: boolean;
}

/**
 * `svn-transfer` event, kind "plan": what a commit will upload or an update will bring, sent once before the
 * work starts. Commit: `bytes_total` is the sum of the local file sizes. Update: `bytes_total` is null when
 * sizes are unknown (more than 2000 files, no answer in 10 s); no plan event at all when even the list failed
 * (then only the progress events below arrive, with `files_total` null). Checkout never has a plan.
 */
export interface TransferPlan {
  op: "commit" | "update";
  kind: "plan";
  files: TransferPlanFile[];
  bytes_total: number | null;
  /** Update only: the revision it goes to (null when unknown). */
  target_revision?: number | null;
}

/**
 * `svn-transfer` event, kind "progress" (at most one per 50 ms, the last one always arrives).
 * Commit phases: "prepare" (svn lists `path`), "transmit" (`files_done` files are uploaded, `path` is the one on the
 * wire now, "" after the last), "finalize", "done" (`revision`). `index` is the position of `path` in the plan (null
 * when not in it). Update / checkout: phase "fetch" per svn status line (`path`, `action`), then "done"
 * (`revision`, `conflicts`). `bytes_*` are null without a plan; update `files_total` is null for a checkout.
 */
export interface TransferProgress {
  op: "commit" | "update" | "checkout";
  kind: "progress";
  phase: "prepare" | "transmit" | "finalize" | "fetch" | "done";
  path?: string;
  index?: number | null;
  /** Update / checkout fetch: U, A, D, G, C, E, R or "tree-conflict". */
  action?: string;
  files_done: number;
  files_total: number | null;
  bytes_done: number | null;
  bytes_total?: number | null;
  /** Phase "done" only. */
  revision?: number;
  /** Phase "done" of an update: paths in conflict. */
  conflicts?: string[];
}

export type TransferEvent = TransferPlan | TransferProgress;

/** A saved svn.simple login from svn's authentication cache. */
export interface SavedAccount {
  realm: string;
  /** Address inside `<...>` of the realm (or the whole realm). */
  server: string;
  username: string;
  /** `keychain`, `wincrypt`, `simple`, ... as reported by svn; empty when absent. */
  password_cache: string;
}

/** One reminder from the local pre-commit check (svn_precommit_check). */
export interface PrecommitFinding {
  kind: "secret" | "debug" | "large" | "unadded";
  /** Path relative to the working copy; for "unadded" the file that is not under version control. */
  file: string;
  /** Line number in the new file (secret / debug). */
  line: number | null;
  /** The whole line (secret / debug); secret values are already masked by the backend. */
  excerpt: string | null;
  /** Rule that matched, e.g. "System.out.println", "gateway.secret". */
  rule: string | null;
  /** Bytes (large). */
  size: number | null;
  /** A file in the same directory that is about to be committed (unadded). */
  sibling: string | null;
}
/** Sorted secret, debug, large, unadded. */
export interface PrecommitReport {
  findings: PrecommitFinding[];
}

// ---- snapshots (time machine) ----
export type SnapshotKind =
  | "revert"
  | "delete_unversioned"
  | "conflict"
  | "tree_conflict"
  | "update"
  | "switch"
  | "merge"
  /** A rename or move (undo with svnFileOpUndo). */
  | "move"
  /** A delete from the file list (undo with svnFileOpUndo). */
  | "delete"
  /** A change of svn:ignore. */
  | "ignore"
  /** A property set or delete. */
  | "prop"
  | "restore"
  /** Reverted commits as local changes (undo with mergeUndo). */
  | "revert_commit"
  /** A file or directory restored to an older revision (undo with svnRestoreUndo). */
  | "restore_rev"
  /** One change of a file reverted (restore with snapshotRestore). */
  | "hunk"
  /** An applied patch (undo with svnPatchUndo). */
  | "patch"
  /** A conflict file before an external merge tool changed it (restore with snapshotRestore). */
  | "extmerge"
  /** A copy made inside the working copy (undo with svnFileOpUndo; it removes the copy). */
  | "copy";

export interface SnapshotSwitchInfo {
  from_url: string;
  from_rev: number;
  to_url: string;
  /** 0 while the switch did not finish. */
  to_rev: number;
  local_changed: number;
  incomplete: boolean;
}

export interface SnapshotMergeInfo {
  source_url: string;
  /** The revisions merged with -c; empty: everything eligible. */
  revs: number[];
  base_url: string;
  base_rev: number;
  status_before: string[];
  incomplete: boolean;
  /** restore_rev snapshots: the paths the restore wrote to. */
  targets?: string[];
}

export interface SnapshotUpdateInfo {
  from_rev: number;
  to_rev: number;
  /** Paths the update was run on (relative to the working copy). */
  targets: string[];
  /** Files with local changes before the update. */
  local_changed: number;
  /** Items this update left in conflict (relative paths); older conflicts are not in it. */
  conflicts?: string[];
}

export interface SnapshotSummary {
  id: string;
  kind: SnapshotKind;
  /** Chinese title, e.g. "还原 3 个文件", "整个文件用服务器的", "更新到 r4824". */
  title: string;
  /** Unix time in milliseconds. */
  created_at: number;
  /** Working copy revision when the snapshot was taken. */
  base_rev: number;
  files_count: number;
  /** Bytes of stored content. */
  bytes: number;
  changed_later_count: number;
  /** Files above the 50 MB limit (name and size only). */
  unsaved_count: number;
  /** True only for the newest update / switch / merge snapshot (of its kind) that has not been undone. */
  undoable: boolean;
  undone: boolean;
  /** Paths of all files, for filtering by name. */
  paths: string[];
  update: SnapshotUpdateInfo | null;
  /** switch snapshots only. */
  switch?: SnapshotSwitchInfo | null;
  /** merge snapshots only. */
  merge?: SnapshotMergeInfo | null;
  /** move / delete snapshots only: what was done, so it can be undone. */
  file_op?: FileOpInfo | null;
}

export interface MoveRecord {
  from: string;
  to: string;
  /** svn knew the item (svn move); false for an untracked item moved on disk. */
  tracked: boolean;
  /** Repaired a rename done in the file manager. */
  fix: boolean;
}

export interface FileOpInfo {
  op: "move" | "delete";
  moves: MoveRecord[];
  targets: string[];
  created_dirs: string[];
  added_dirs: string[];
}

/** What a restore does to a file. */
export type RestoreAction =
  | "write"
  | "write_add"
  | "write_untracked"
  | "write_mine"
  | "write_replace"
  | "delete"
  | "mkdir_add"
  | "props";

export interface SnapshotFile {
  path: string;
  node: "file" | "dir";
  /** svn status when stored: modified, added, deleted, replaced, unversioned, conflicted or normal. */
  status_before: string;
  /** Added with history (A+); restored as a plain add. */
  history: boolean;
  restore_action: RestoreAction;
  size: number;
  /** False when the file was above the size limit and only its name and size were recorded. */
  stored: boolean;
  changed_later: boolean;
  /** Modification time (ms) of the current file when it changed later; null otherwise. */
  changed_at: number | null;
  exists_now: boolean;
  /** Current change against the base; only for files changed later. */
  current_stats: { added: number; removed: number } | null;
  has_props: boolean;
}

export interface SnapshotDetail extends SnapshotSummary {
  files: SnapshotFile[];
}

export type SnapshotPreviewMode = "then" | "current";
export type RestoreChoice = "keep" | "overwrite";

export interface RestoreFileResult {
  path: string;
  status: "restored" | "kept" | "failed" | "cancelled";
  /** The original failure text when status is "failed". */
  message: string | null;
}

export interface RestoreResult {
  files: RestoreFileResult[];
  restored: number;
  kept: number;
  failed: number;
  cancelled: boolean;
  /** Snapshot of the current content saved before overwriting files changed later. */
  new_snapshot_id: string | null;
}

export interface UndoUpdateResult {
  /** Working copy revision after the undo. */
  revision: number;
  files: RestoreFileResult[];
  restored: number;
  failed: number;
  cancelled: boolean;
  new_snapshot_id: string | null;
}

export interface SnapshotUsage {
  /** Snapshots only; stashes are counted apart. */
  total_bytes: number;
  total_count: number;
  stash_bytes: number;
  stash_count: number;
  workspaces: { path: string; count: number; bytes: number; stash_count: number; stash_bytes: number }[];
}
export interface SnapshotClearReport {
  removed: number;
  freed_bytes: number;
}

// ---- change groups (changelists) ----
export interface ChangelistInfo {
  name: string;
  /** Files with local changes in the group. */
  count: number;
  /** All files svn has in the group, unchanged ones included. */
  total: number;
  /** No file in svn: the group exists only in OpenSvn (kept per working copy on this machine). */
  local_only: boolean;
}
export interface ChangelistSkipped {
  path: string;
  reason: "directory" | "unversioned";
}
export interface ChangelistMoved {
  path: string;
  /** The group the file was in before. */
  from: string;
}
export interface ChangelistAddResult {
  /** The name after trimming. */
  name: string;
  added: string[];
  skipped: ChangelistSkipped[];
  moved: ChangelistMoved[];
}
export interface ChangelistRemoveResult {
  removed: string[];
}
export interface ChangelistRenameResult {
  name: string;
  moved: number;
}
export interface ChangelistDeleteResult {
  removed: number;
}

// ---- stash ----
export interface StashSummary {
  id: string;
  name: string;
  created_at: number;
  /** Working copy revision when it was stashed. */
  base_rev: number;
  files_count: number;
  bytes: number;
  include_untracked: boolean;
  /** The change groups the files came from. */
  groups: string[];
  paths: string[];
}
export type StashCollideReason = "changed_now" | "base_changed";
export interface StashFile {
  path: string;
  node: "file" | "dir";
  status_before: string;
  history: boolean;
  restore_action: "write" | "write_add" | "write_untracked" | "write_replace" | "delete" | "props";
  size: number;
  changelist: string | null;
  base_rev: number | null;
  /** Taking it back would meet a different current state. */
  collides: boolean;
  collide_reason: StashCollideReason | null;
  /** Modification time of the current file (ms) for `changed_now`. */
  changed_at: number | null;
  exists_now: boolean;
  current_stats: { added: number; removed: number } | null;
}
export interface StashDetail extends StashSummary {
  files: StashFile[];
}
export interface StashSkipped {
  path: string;
  reason: "conflicted" | "missing" | "directory" | "unversioned" | "unchanged";
}
export interface StashSaveResult {
  id: string;
  name: string;
  stashed: number;
  skipped: StashSkipped[];
}
export interface StashApplyResult {
  files: RestoreFileResult[];
  restored: number;
  kept: number;
  failed: number;
  cancelled: boolean;
  /** Snapshot of the current content saved before overwriting. */
  new_snapshot_id: string | null;
  /** The stash is gone (all files came back and `drop` was set). */
  dropped: boolean;
  /** Files still in the stash. */
  remaining: number;
}

// ---- branches, tags, switch, merge ----

export type RefKind = "trunk" | "branch" | "tag" | "other";

export interface RepoLayout {
  repo_root: string;
  /** The URL before trunk / branches / tags; null when the working copy is on a non-standard path. */
  project_root: string | null;
  /** `name`: "trunk", the branch / tag name, or (other) the path inside the repository. */
  current: { kind: RefKind; name: string; url: string };
  branches_url: string | null;
  tags_url: string | null;
}

export interface BranchItem {
  kind: "trunk" | "branch" | "tag";
  name: string;
  url: string;
  rev: number;
  author: string;
  /** ISO date from svn. */
  date: string;
}

export interface RepoBranches {
  project_root: string | null;
  has_trunk: boolean;
  has_branches_dir: boolean;
  has_tags_dir: boolean;
  /** The repository's HEAD revision; null when it could not be read. */
  head: number | null;
  items: BranchItem[];
}

export interface RepoListEntry {
  name: string;
  kind: "dir" | "file";
  url: string;
  size: number | null;
  rev: number;
  author: string;
  date: string;
}

export interface BranchCreateParams {
  path: string;
  kind: "branch" | "tag";
  from_url: string;
  from_rev: "HEAD" | number;
  to_url: string;
  /** What is checked for forbidden characters; the last segment of `to_url` when absent. */
  name?: string;
  message: string;
  /** Create missing parent directories too (svn copy --parents). */
  parents?: boolean;
  /** Branches only. */
  switch_after?: boolean;
  credentials?: Credentials;
}

export interface SwitchResult {
  revision: number;
  changed: number;
  conflicts: string[];
  /** The `switch` snapshot (null with skipSnapshot). */
  snapshot_id: string | null;
}

export interface BranchCreateResult {
  revision: number;
  url: string;
  server_message?: string;
  post_commit_warning?: string;
  switched?: SwitchResult;
  /** The copy worked, the switch after it did not. */
  switch_error?: CommandError;
}

export interface SwitchUndoResult {
  revision: number;
  files: RestoreFileResult[];
  restored: number;
  kept: number;
  failed: number;
  cancelled: boolean;
  conflicts: string[];
  new_snapshot_id: string | null;
}

export interface MergePrecheck {
  local_changes: number;
  conflicts: number;
  mixed_revisions: boolean;
  min_rev: number;
  max_rev: number;
}

export interface MergePreviewFile {
  path: string;
  /** Content column: A, D, U, G, C, E, R; empty when only properties change. */
  status: string;
  /** Property column: U, G, C or empty. */
  prop_status: string;
  conflict: boolean;
  prop: boolean;
  /** Only svn:mergeinfo changes here. */
  mergeinfo: boolean;
}

export interface MergePreview {
  files: MergePreviewFile[];
  skipped: string[];
}

export interface MergeResult {
  changed: number;
  conflicts: string[];
  mergeinfo_changed: boolean;
  snapshot_id: string | null;
  suggested_message: string;
}

// ---- after commit: revert commits, restore to a revision, compare, relocate ----

export interface RevInfo {
  revision: number;
  author: string;
  date: string;
  message: string;
  /** First line of the message. */
  summary: string;
  /** Paths the commit changed (0 when the log could not be read). */
  files: number;
  /** The commit only created a branch or tag: it cannot be reverted. */
  branch_creation: boolean;
}

export interface RevertPrecheck {
  local_changes: number;
  conflicts: number;
  mixed_revisions: boolean;
  min_rev: number;
  max_rev: number;
  /** The newest revision the working copy has. */
  wc_revision: number;
  /** Requested revisions newer than the working copy. */
  not_updated: number[];
  /** Requested revisions that only created a branch or tag. */
  branch_creation: number[];
  /** The requested commits, newest first. */
  revisions: RevInfo[];
  can_revert: boolean;
  blocked_kind: "not_in_working_copy" | "refused" | "not_clean" | "mixed_revisions" | null;
  blocked_reason: string | null;
}

export interface RevertPreview {
  files: MergePreviewFile[];
  skipped: string[];
}

export interface RevertResult {
  changed: number;
  conflicts: string[];
  files: MergePreviewFile[];
  mergeinfo_changed: boolean;
  /** Snapshot of kind revert_commit; `mergeUndo` goes back to before the revert. */
  snapshot_id: string | null;
  /** `撤销 r4821：<首行>`; several commits: `撤销 r4821、r4817`, a blank line, one `r4821 <首行>` line each. */
  suggested_message: string;
}

export type RestoreMode = "current" | "original";

export interface RestoreOptions {
  /** `normal`: still there; `renamed`; `deleted`; `absent`: did not exist yet at that revision. */
  kind: "normal" | "renamed" | "deleted" | "absent";
  /** `file` or `dir` as it was at the revision (empty for `absent`). */
  node_kind: "file" | "dir" | "";
  target: string;
  /** renamed: where it is now (relative to the working copy). */
  current_path: string | null;
  /** renamed / deleted: the revision that moved or removed it, and who and why. */
  changed_rev: number | null;
  changed_author: string | null;
  changed_message: string | null;
  /** Something is at `target` in the working copy now. */
  exists_now: boolean;
  /** The file that would be overwritten has local changes (a directory: anything inside has). */
  has_local_changes: boolean;
  base_revision: number;
}

export interface RestoreRevResult {
  node_kind: "file" | "dir" | "";
  /** `overwrite` (file content replaced), `copy` (added back with history) or `merge` (directory). */
  action: "overwrite" | "copy" | "merge";
  /** Where the result is, relative to the working copy. */
  path: string;
  /** The command that ran, for display. */
  command: string;
  changed: number;
  files: MergePreviewFile[];
  conflicts: string[];
  /** Snapshot of kind restore_rev; `svnRestoreUndo` goes back to before the restore. */
  snapshot_id: string | null;
}

export interface RestoreUndoResult {
  reverted: string[];
  removed: string[];
  failed: string[];
  /** Local content from before the restore, written back. */
  files: { path: string; status: "restored" | "kept" | "failed" | "cancelled"; message: string | null }[];
  new_snapshot_id: string | null;
}

/** The newer side of a comparison: a revision number or "WORKING". */
export type CompareSide = number | "WORKING";

export interface CompareFile {
  /** Relative to the compared path (`.` is the path itself). */
  path: string;
  kind: "file" | "dir";
  item: "added" | "deleted" | "modified" | "none";
  /** Property changes: none / added / deleted / modified. */
  props: "none" | "added" | "deleted" | "modified";
  /** Compared with the working copy: the file has local changes. */
  local_change: boolean;
  conflicted: boolean;
}

export interface CompareResult {
  rev_a: number;
  /** null: compared with the working copy. */
  rev_b: number | null;
  target: string;
  files: CompareFile[];
}

export interface RelocateOther {
  path: string;
  name: string;
  url: string;
  uuid: string;
  uuid_match: boolean;
}

export interface RelocateCheck {
  old_root: string;
  new_root: string;
  old_uuid: string;
  new_uuid: string;
  same_repository: boolean;
  /** The working copy URL after the change. */
  new_wc_url: string;
  /** The new address points where the working copy is (only the server part differs). */
  path_matches: boolean;
  /** Other registered working copies of the same server. */
  others: RelocateOther[];
  can_relocate: boolean;
  reason: string | null;
}

export interface RelocateResult {
  url: string;
  /** The working copy first, then the chosen others. */
  outcomes: { path: string; ok: boolean; error: CommandError | null }[];
}

export interface MergeUndoResult {
  reverted: number;
  /** Untracked files / directories the merge left that were deleted. */
  removed: string[];
  failed: string[];
  new_snapshot_id: string | null;
  clean: boolean;
}

// ---- server management (PLAN P3, local node) ----

export interface ServerSchedule {
  enabled: boolean;
  /** Local time, HH:MM. */
  time: string;
  /** Scheduled backups kept per repository; 0 keeps all. */
  keep: number;
  /** Days the backup runs on, 0 = Sunday .. 6 = Saturday; empty means every day. */
  weekdays: number[];
  /** Local date (YYYY-MM-DD) the schedule last ran. */
  last_run?: string | null;
}

export interface ServerNode {
  /** `local`, or `ssh-xxxxxxxx` for a remote node. */
  id: string;
  /** `local` or `ssh`. */
  kind: "local" | "ssh" | string;
  name: string;
  root: string;
  port: number;
  backup_dir: string;
  schedule: ServerSchedule;
  /** Who may connect: `all` (0.0.0.0) or `local` (127.0.0.1); applies when svnserve restarts. */
  listen: "all" | "local";
  /** A directory searched first for svnadmin / svnserve / svnlook; empty uses the usual places. */
  tools_dir: string;
  /** SSH nodes: the connection. Passwords and passphrases are in the system keychain, never here. */
  host?: string;
  ssh_port?: number;
  user?: string;
  auth?: "key" | "password";
  /** Private key on this computer; `~` is this computer's home directory. */
  key_path?: string;
}

/** The patch of `serverNodeSet`; every field is optional. */
export interface ServerNodePatch {
  name?: string;
  root?: string;
  port?: number;
  backup_dir?: string;
  schedule?: { enabled?: boolean; time?: string; keep?: number; weekdays?: number[] };
  listen?: "all" | "local";
  /** Empty string clears it; a directory that does not exist is refused. */
  tools_dir?: string;
  /** SSH nodes only. Changing one of these closes the open connection. */
  host?: string;
  ssh_port?: number;
  user?: string;
  auth?: "key" | "password";
  key_path?: string;
}

/** What the user typed for a remote node. `secret` is the key passphrase or the password; it goes to the keychain only. */
export interface SshNodeDraft {
  name: string;
  host: string;
  sshPort?: number;
  user: string;
  auth?: "key" | "password";
  keyPath?: string;
  secret?: string;
  /** Empty or missing: find the repository root on the server. */
  root?: string;
}

export interface SshProbeStep {
  key: "connect" | "auth" | "tools" | "root";
  ok: boolean;
  message?: string;
  /** The `tools` step: the required tools that are not there. */
  missing?: string[];
  /** What the step found (tools with versions, the root) or printed. */
  output?: string;
  fix_command?: string;
  fix_note?: string;
  /** The error kind of a failed step: `ssh_host_unknown`, `ssh_host_changed`, `ssh_unreachable`, `ssh_auth_failed`, `tool_missing`. */
  kind?: ErrorKind;
}

/** Steps stop at the first failure; later steps are not present. */
export interface SshProbeResult {
  steps: SshProbeStep[];
  fingerprint?: SshFingerprint;
  /** ssh_host_changed: the trusted key. */
  old_fingerprint?: SshFingerprint;
  os?: string;
  root_found?: string;
}

export interface SshAddResult {
  /** Saved only when every step passed, which includes a trusted host key. */
  saved: boolean;
  node: ServerNode | null;
  probe: SshProbeResult;
}

export interface ServerToolInfo {
  name: string;
  path: string;
  version: string;
}

export interface ServerToolEntry {
  name: string;
  required: boolean;
  found: ServerToolInfo | null;
}

export interface ServerInstallNote {
  /** `brew` | `official_packages` */
  method: string;
  command: string | null;
  url: string | null;
  note: string;
}

export interface ServerToolsReport {
  tools: ServerToolEntry[];
  /** Required tools that were not found. */
  missing: string[];
  install: ServerInstallNote | null;
}

/** `running` (started by OpenSvn), `stopped`, `external` (another svnserve answers), `port_in_use`. */
export type ServerState = "running" | "stopped" | "external" | "port_in_use";

export interface ServerStatus {
  /** Remote nodes: only `running` or `stopped` (svnserve is looked at, never started or stopped). */
  state: ServerState;
  pid: number | null;
  port: number;
  root: string;
  /** Unix seconds. */
  started_at: number | null;
  uptime_secs: number | null;
  local_url: string;
  lan_urls: string[];
  lan_addresses: string[];
  /** Remote node (the fields below only exist then). */
  remote?: boolean;
  /** `systemd` or `process`. */
  manager?: "systemd" | "process";
  /** One line: "运行中（进程 svnserve，pid 412）", "没有检测到 svnserve 进程", ... */
  message?: string;
  /** `user@host:ssh_port` */
  ssh?: string;
  fingerprint?: SshFingerprint;
}

export interface ServerAutostart {
  platform: "macos" | "windows" | "unsupported";
  plist_text: string;
  plist_path: string;
  install_commands: string[];
  remove_commands: string[];
  note: string;
}

export interface ServerFirewall {
  platform: "macos" | "windows" | "unsupported";
  /** macOS: opens the system settings page. */
  settings_url: string;
  install_commands: string[];
  remove_commands: string[];
  note: string;
}

export interface AdminRepo {
  name: string;
  path: string;
  size_bytes: number;
  youngest: number | null;
  /** UTC; null while the repository has no commit. */
  last_date: string | null;
  last_author: string | null;
  last_message: string | null;
  uuid: string | null;
}

export interface AdminRepoInfo extends AdminRepo {
  fs_format: number | null;
  anon_access: string | null;
  auth_access: string | null;
  password_db: string | null;
  authz_db: string | null;
  has_hooks: string[];
}

/** A directory directly under a repository path (`repoAdminTree`). */
export interface AdminTreeEntry {
  name: string;
  /** `/trunk/src` */
  path: string;
}

/** What a path is in a repository's HEAD (`repoAdminPathKinds`); `null` when it is not there. */
export interface AdminPathKind {
  path: string;
  kind: "dir" | "file" | null;
}

export interface AdminRepoUrls {
  local: string;
  lan: string[];
}

export interface RepoUser {
  name: string;
  groups: string[];
  /** The passwd line is commented out: it cannot log in. */
  disabled: boolean;
}

export interface RepoGroup {
  name: string;
  members: string[];
}

export interface ConfFileUse {
  path: string;
  exists: boolean;
  /** Repositories whose svnserve.conf points at this file. */
  used_by: string[];
}

export interface UsersOverview {
  users: RepoUser[];
  groups: RepoGroup[];
  passwd: ConfFileUse;
  authz: ConfFileUse;
  /** passwd keeps passwords as plain text. */
  plain_text_passwords: boolean;
}

/** An account as created or reset: the password is in this one reply only. */
export interface CreatedCredential {
  name: string;
  password: string;
}

export interface AuthzRule {
  /** `user`, `@group`, `&alias`, `*`, `$authenticated`, `$anonymous`, optionally `~`-negated. */
  principal: string;
  /** `rw`, `r`, or empty for no access. */
  access: "rw" | "r" | "";
}

export interface AuthzSection {
  repo: string | null;
  path: string;
  rules: AuthzRule[];
  line: number;
}

export interface AuthzParseError {
  line: number;
  message: string;
}

export interface AuthzParsed {
  groups: { name: string; members: string[]; line: number }[];
  aliases: [string, string][];
  sections: AuthzSection[];
  errors: AuthzParseError[];
}

export interface AuthzSnapshot {
  path: string;
  exists: boolean;
  text: string;
  sha256: string;
  parsed: AuthzParsed;
  shared_by: string[];
}

export interface AuthzPreview {
  changed: boolean;
  /** Unified diff of the file. */
  diff: string;
  errors: AuthzParseError[];
  /** What `svnauthz validate` printed, when it found a problem. */
  validate_output: string | null;
  valid: boolean;
  /** Nobody could write anywhere after saving. */
  locked_out: boolean;
  /** Repositories whose `/` nobody can write in the new text; "" stands for a new one. */
  locked_repos: string[];
  /** The file changed on the server after `baseSha256` was read. */
  changed_since_read: boolean;
  current_sha256: string;
  new_sha256: string;
  parsed: AuthzParsed;
}

export interface AuthzSaveResult {
  sha256: string;
  /** conf/authz.bak-<time>, or null when there was no file. */
  backup: string | null;
}

export interface AuthzBackup {
  id: string;
  /** Unix seconds. */
  time: number | null;
  size_bytes: number;
}

export interface AuthzEffective {
  user: string | null;
  repo: string;
  path: string;
  /** `rw`, `r`, or empty for no access. */
  access: "rw" | "r" | "";
  /** The section whose rules decided it; null when nothing matched. */
  section: string | null;
  matched: AuthzRule[];
}

export interface AuthzRuleEdit {
  repo?: string | null;
  path: string;
  /** null removes the section. */
  rules: AuthzRule[] | null;
}

export interface ProtectBranchParams {
  repo?: string | null;
  /** The directory to protect, e.g. `/trunk`. */
  target: string;
  adminGroup: string;
  /** Subdirectories (or files) that stay writable; a bare name means `<target>/<name>`. */
  writable?: string[];
  /** Groups that get rw on those; empty means everybody. */
  restrictedGroups?: string[];
  /** Start from this text instead of the file on the server. */
  baseText?: string;
  baseSha256?: string;
}

export interface ProtectBranchPreview {
  /** The new authz text (nothing is written). */
  text: string;
  preview: AuthzPreview;
  side_effects: string[];
}

export interface HookConfig {
  /** Accounts allowed to merge; letters, digits and . _ @ - only. */
  admins: string[];
  /** Protected paths in the repository, e.g. /trunk. */
  protected: string[];
  /** What the refused user sees, as it is. */
  message: string;
}

export interface HookFile {
  name: string;
  content: string;
  /** `guard` | `config` | `chain` */
  role: string;
}

export interface HookStatus {
  platform: "unix" | "windows";
  installed: boolean;
  config: HookConfig | null;
  svnlook: string | null;
  /** The repository's own pre-commit kept after the merge check (pre-commit.local). */
  chained_original: string | null;
  /** A pre-commit that OpenSvn has not chained yet. */
  existing_pre_commit: string | null;
  /** It is the unchanged SVN sample: only backed up, not kept running. */
  existing_sample?: boolean;
  files: string[];
  backups: string[];
  /** Files svnserve's account may not be able to use (config not readable by others, script not executable). */
  permission_issues: string[];
  /** The pre-commit that runs the merge check is switched off. */
  disabled: boolean;
  /** An earlier release's script, untouched: `hook_install` with `config` updates it. */
  outdated: boolean;
  /** The script was edited by hand. */
  modified: boolean;
  /** Outdated, and a protected path has characters beyond ASCII: merges into it are not stopped. */
  non_ascii_unprotected: boolean;
}

export interface HookPreview {
  platform: "unix" | "windows";
  files: HookFile[];
  existing_pre_commit: string | null;
  /** It is the unchanged SVN sample: only backed up, not kept running. */
  existing_sample?: boolean;
  config: HookConfig;
}

export interface HookSelftestCase {
  name: string;
  user: string;
  expected: "reject" | "allow";
  actual: string | null;
  ok: boolean;
  detail: string | null;
}

export interface HookSelftest {
  /** `svnmucc` (test transactions) or `static` (files only). */
  method: "svnmucc" | "static";
  ok: boolean;
  cases: HookSelftestCase[];
  notes: string[];
}

export interface BackupEntry {
  repo: string;
  /** Directory name = local time stamp, YYYYMMDD-HHMMSS. */
  id: string;
  path: string;
  /** Unix seconds. */
  time: number | null;
  size_bytes: number;
  revision: number | null;
  /** `before-delete`: the backup a remote node makes before it removes a repository. */
  how: "manual" | "scheduled" | "before-delete";
  ok: boolean;
  error: string | null;
}

/** What `repoAdminDelete` returns. A remote node has no trash, so it backs up first. */
export interface RepoDeleteResult {
  backup: BackupEntry | null;
}

export interface BackupRestoreResult {
  revision_before: number | null;
  revision_after: number | null;
  /** svnserve was running and OpenSvn started it again. */
  restarted: boolean;
  /** Remote node (no trash): where the repository as it was before the restore was kept. */
  old_copy?: string;
}

/** `svn-progress` events of a backup or restore carry these extras (op `backup` / `restore`). */
export interface BackupProgress {
  op: "backup" | "restore";
  repo: string;
  line: string;
  files_done: number;
  phase: "start" | "copy" | "done";
}

/** The `server-backup` event: one scheduled backup finished. */
export interface ScheduledBackupResult {
  node?: string;
  repo: string;
  ok: boolean;
  id: string | null;
  error: string | null;
}


// ---- all files ----
export interface LockData {
  owner: string;
  comment?: string | null;
  /** ISO time the lock was taken. */
  created?: string | null;
  /** ISO time the lock expires; most locks do not. */
  expires?: string | null;
}

/** One direct child of a directory (`wc_list_dir`). Not sorted. */
export interface DirItem {
  name: string;
  /** Relative to the working copy root, `/` separated. */
  path: string;
  kind: "file" | "dir" | "symlink";
  /** svn's item status: normal, modified, added, deleted, replaced, missing, unversioned, ignored, conflicted, external, incomplete, obstructed, merged; `excluded` for a directory taken out of the working copy (not on disk). */
  status: string;
  prop_status: "none" | "normal" | "modified" | "conflicted" | string;
  revision: number | null;
  commit_revision: number | null;
  commit_author: string | null;
  commit_date: string | null;
  /** This working copy holds the item's lock token. */
  locked: boolean;
  /** The lock this working copy holds; the server's lock comes from `svnLockInfo`. */
  lock: LockData | null;
  switched: boolean;
  /** An external definition's checkout, or an item below one. */
  external: boolean;
  needs_lock: boolean;
  has_props: boolean;
  /** Names of the item's properties. */
  props: string[];
  moved_from: string | null;
  moved_to: string | null;
  /** Added with history (a copy or the target of a move). */
  copied: boolean;
  /** Modification time on disk, ms since the epoch; null when it is not on disk. */
  mtime: number | null;
  size: number | null;
  readonly: boolean;
  /** Directories: how many items below it have changes (from the last full status); null when unknown. */
  child_changes: number | null;
  /** Directories: the checkout depth, or "exclude" for a directory taken out of the working copy (status "excluded"). */
  depth?: "empty" | "files" | "immediates" | "infinity" | "exclude" | null;
}

export interface PropEntry {
  name: string;
  value: string;
}

export interface ItemDetail {
  path: string;
  name: string;
  kind: "file" | "dir" | "symlink" | null;
  versioned: boolean;
  exists_on_disk: boolean;
  size: number | null;
  mtime: number | null;
  url: string | null;
  relative_url: string | null;
  repository_root: string | null;
  revision: number | null;
  last_changed_revision: number | null;
  last_changed_author: string | null;
  last_changed_date: string | null;
  /** The message of the last commit that changed the item. */
  last_message: string | null;
  schedule: string | null;
  lock: LockData | null;
  props: PropEntry[];
}

export interface LockFailure {
  path: string;
  error: CommandError;
}

/** svnLock / svnUnlock: `done` worked, `failed` did not (when none worked the call rejects with the first error). */
export interface LockOutcome {
  done: string[];
  failed: LockFailure[];
}

/** none: not locked; mine: this working copy holds it; other: locked by someone else (O); broken: our token is dead (B); stolen: another lock replaced ours (T). */
export type LockState = "none" | "mine" | "other" | "broken" | "stolen";

export interface LockInfo {
  path: string;
  state: LockState;
  local: LockData | null;
  server: LockData | null;
}

/** file: the file's name; pattern: `*.ext`; dir: a directory's name. */
export type IgnoreMode = "file" | "pattern" | "dir";

export interface IgnoreChange {
  /** The directory the property is on (`.` for the root). */
  dir: string;
  before: string;
  after: string;
  added: string[];
  removed: string[];
}

export interface IgnoreResult {
  changes: IgnoreChange[];
  snapshot_id: string | null;
}

export interface MoveResult {
  snapshot_id: string | null;
  moved: MoveRecord[];
}

export interface DeleteFilesResult {
  snapshot_id: string | null;
  deleted: string[];
}

export interface FileOpUndoFailure {
  path: string;
  message: string;
}

export interface FileOpUndoResult {
  restored: number;
  failed: FileOpUndoFailure[];
}

export interface RenameCandidate {
  missing: string;
  untracked: string;
  confidence: "same_content" | "similar_name";
}

export interface PropResult {
  snapshot_id: string | null;
}

// ---- diff options, revert one change, patches, external tools (2.2.0) ----

/** The diff view's two switches; stored in the settings as `diff_options` and sent with `svnDiff` / `svnCompareFile`. */
export interface DiffOptions {
  /** `-x -w`. */
  ignore_space: boolean;
  /** `-x --ignore-eol-style`. */
  ignore_eol: boolean;
}

/** One "place" of a diff: a run of changed lines with no unchanged line between. Old / new line numbers are 1-based; for a pure insertion `old_count` is 0 and `old_start` is the old line it goes before (likewise `new_*` for a pure deletion). */
export interface ChangeGroup {
  old_start: number;
  old_count: number;
  new_start: number;
  new_count: number;
}

/** Extra fields of a diff (all optional; absent means false / none). */
export interface DiffFile {
  /** With options on: changed lines (added + removed) the options hide. */
  hidden_lines?: number;
  /** With options on: the plain diff has changes and the shown one has none. */
  whitespace_only?: boolean;
  /** Nearly all changed lines are only line ends (at most a tenth stay with ignore-eol). */
  eol_mostly?: boolean;
  /** The places of the shown diff, in file order. */
  changes?: ChangeGroup[];
  /** Working-copy diffs of text files: pass back to `svnRevertHunk`. */
  fingerprint?: string;
}

/** The ids of the external tools: Kaleidoscope, FileMerge, VS Code, BBEdit, Beyond Compare, P4Merge, WinMerge, TortoiseMerge. */
export type ExtToolId =
  | "kaleidoscope"
  | "filemerge"
  | "vscode"
  | "bbedit"
  | "beyond_compare"
  | "p4merge"
  | "winmerge"
  | "tortoisemerge";

/** `diff_tool`: "none", a tool id or "custom". `merge_tool`: "same" (the compare tool), "none", a tool id or "custom". */
export interface ExtToolsSettings {
  diff_tool: string;
  merge_tool: string;
  /** Used when `diff_tool` is "custom"; variables $LEFT $RIGHT $LEFT_TITLE $RIGHT_TITLE. */
  custom_diff: string;
  /** Used when the conflict tool is "custom" (may be empty); also $BASE $MINE $THEIRS $MERGED. */
  custom_merge: string;
}

export interface AppSettings {
  /** Always present from the backend (optional only so that older mocks still type-check). */
  diff_options?: DiffOptions;
  ext_tools?: ExtToolsSettings;
}

export interface ExtTool {
  id: ExtToolId;
  name: string;
  found: boolean;
  /** The program that was found. */
  path: string | null;
  can_diff: boolean;
  can_merge: boolean;
  /** The command with its variables, for showing. */
  diff_command: string;
  merge_command: string | null;
  /** "随 Xcode 安装" for FileMerge. */
  note: string | null;
}

export interface ExtToolsReport {
  platform: "macos" | "windows" | "linux";
  /** Every tool supported on this platform, found or not. */
  tools: ExtTool[];
}

export interface ExtToolOpened {
  tool: string;
  program: string;
  left: string | null;
  right: string | null;
}

export interface ExtMergeResult {
  tool: string;
  exit_code: number | null;
  /** `<<<<<<<` lines left in the result file, and their 1-based line numbers. */
  remaining: number;
  marker_lines: number[];
  /** The result file differs from before the tool ran. */
  file_changed: boolean;
  /** The conflict file as it was before (time machine kind `extmerge`). */
  snapshot_id: string | null;
}

export interface HunkRef extends ChangeGroup {
  fingerprint: string;
}

export interface HunkReverted {
  /** The whole file before the change was reverted (kind `hunk`); restore it with `snapshotRestore`. */
  snapshot_id: string | null;
  /** The file now; pass it with the next place of the same file. */
  fingerprint: string | null;
}

/** What to write: local changes (`targets`, all when absent), a commit (`revision`, `targets` narrows it) or a comparison. */
export interface PatchSource {
  targets?: string[];
  revision?: number;
  compare?: { rev_a: number; rev_b: CompareSide; target?: string | null };
}

export interface PatchSkip {
  path: string;
  reason: "conflict" | "binary" | "unversioned" | "missing" | "unchanged";
  /** Ready to show. */
  message: string;
}

export interface PatchFileStat {
  path: string;
  status: "modified" | "added" | "deleted";
  added: number;
  removed: number;
  /** Properties change too. */
  props: boolean;
}

export interface PrecommitSecret {
  kind: "secret";
  file: string;
  line: number | null;
  excerpt: string | null;
  rule: string | null;
}

export interface PatchCreated {
  /** The patch text; save it with `dialog:save-text`. */
  text: string;
  files: PatchFileStat[];
  skipped: PatchSkip[];
  /** Added lines that look like secrets; the patch is plain text. */
  secrets: PrecommitSecret[];
  added: number;
  removed: number;
  git: boolean;
  command: string;
}

export interface PatchHunkNote {
  header: string;
  offset?: number;
  fuzz?: number;
}

export interface PatchRejectedHunk {
  header: string;
  old_start: number;
  /** The hunk as the patch wrote it (at most 60 lines). */
  lines: string[];
}

export interface PatchFilePreview {
  /** Relative to the working copy, after stripping. */
  path: string;
  /** As the patch wrote it. */
  patch_path: string;
  /** What the patch does (reversed when `reverse`). */
  kind: "modify" | "add" | "delete";
  /** `update`, `add`, `delete`, `conflict` (a hunk does not fit), `merged` (already in), `missing`, `other`. */
  action: "update" | "add" | "delete" | "conflict" | "merged" | "missing" | "other";
  hunks: number;
  rejected: number;
  already_applied: number;
  offsets: PatchHunkNote[];
  fuzzy: PatchHunkNote[];
  rejected_hunks: PatchRejectedHunk[];
  added_lines: number;
  removed_lines: number;
  /** The file has local changes the patch would go on top of. */
  local_changes: boolean;
  missing: boolean;
}

export interface StripCandidate {
  strip: number;
  found: number;
  missing: number;
}

export interface PatchPreview {
  /** False when the file has no patch content at all. */
  is_patch: boolean;
  reverse: boolean;
  /** The level used. */
  strip: number;
  /** The level was picked by looking at the paths. */
  auto_strip: boolean;
  /** How many files line up at strip 0, 1 and 2. */
  strips: StripCandidate[];
  files: PatchFilePreview[];
  /** Files svn can change (found, not every hunk rejected). */
  applicable: number;
  missing: number;
  rejected_hunks: number;
  local_change_files: number;
  added_dirs: string[];
  notes: string[];
  raw: string;
  command: string;
}

export interface PatchApplied {
  /** Undo with `svnPatchUndo`. */
  snapshot_id: string | null;
  files: PatchFilePreview[];
  changed: number;
  rejected_hunks: number;
  /** Reject files the patch left (`<file>.svnpatch.rej`), relative to the working copy. svn ignores `*.rej`, so status does not list them. */
  rejects: string[];
  raw: string;
  strip: number;
}

export interface PatchUndone {
  reverted: string[];
  removed: string[];
  failed: string[];
  files: RestoreFileResult[];
  new_snapshot_id: string | null;
}

export interface RejectsCleaned {
  removed: string[];
  failed: string[];
}

/** What an applied patch did (patch snapshots only). */
export interface SnapshotPatchInfo {
  patch_name: string;
  strip: number;
  reverse: boolean;
  touched: string[];
  /** Files and directories the patch created; the undo deletes them. */
  added: string[];
  added_dirs: string[];
  rejects: string[];
}

export interface SnapshotSummary {
  /** patch snapshots only. */
  patch?: SnapshotPatchInfo | null;
}

// ---- repository browser (2.3.0) ----
/** A repository bookmark: one per repository root, added by hand or taken from the registered working copies. */
export interface RepoBookmark {
  /** The repository root; the key every bookmark call takes. */
  id: string;
  url: string;
  /** Where it opens, below the root, decoded (`/trunk`; "" for the root). */
  start: string;
  /** The URL of `start`. */
  start_url: string;
  name: string;
  source: "manual" | "workspace";
  hidden: boolean;
  uuid: string;
  /** The registered working copies of this repository. */
  workspaces: { path: string; name: string }[];
}
export interface RepoBookmarkAdded {
  bookmark: RepoBookmark;
  /** The repository already had a bookmark; nothing new was made (a hidden one is shown again). */
  existed: boolean;
}
/** One entry of `repoListAt`: a `RepoListEntry` with the repository lock. */
export interface RepoEntry {
  name: string;
  kind: "dir" | "file";
  url: string;
  /** Files only. */
  size: number | null;
  /** The revision the item last changed in. */
  rev: number;
  author: string;
  date: string;
  lock?: LockData | null;
}
export interface RepoInfo {
  url: string;
  root: string;
  uuid: string;
  kind: "dir" | "file";
  /** `^/trunk/...` */
  relative_url: string;
  /** The revision looked at (HEAD without one). */
  revision: number;
  last_changed_revision: number | null;
  last_changed_author: string | null;
  last_changed_date: string | null;
  size: number | null;
  lock: LockData | null;
}
export interface RepoCat {
  kind: "text" | "image" | "binary";
  /** svn:mime-type (an image without one gets the type its extension says). */
  mime: string | null;
  size: number | null;
  bytes_read: number;
  /** The file is longer than what was read. */
  truncated: boolean;
  /** Text files: the part read. */
  text: string | null;
  /** Images: the whole file, base64; null when it is longer than `maxBytes`. */
  base64: string | null;
}
export interface RepoProp {
  name: string;
  value: string;
}
/** The result of a change on the server: the revision it made and the addresses that exist afterwards (empty for a delete). */
export interface RepoEditResult {
  revision: number;
  urls: string[];
  server_message?: string;
  post_commit_warning?: string;
}
export interface RepoLockResult {
  url: string;
  lock: LockData | null;
}
export type CheckoutDepth = "empty" | "files" | "immediates" | "infinity";
export interface DepthResult {
  /** `exclude` or the depth that was set. */
  depth: CheckoutDepth | "exclude";
  revision: number | null;
}
export interface ImportTopItem {
  name: string;
  kind: "file" | "dir";
  /** Files that will be imported (a file counts 1). */
  files: number;
  bytes: number;
}
export interface ImportSkippedRule {
  rule: string;
  /** Files skipped by this rule (the files inside a skipped directory count). */
  count: number;
  /** A few skipped paths, relative to the folder. */
  examples: string[];
}
export interface ImportPreview {
  files: number;
  dirs: number;
  bytes: number;
  /** The first level of what will be imported: directories first, then files. */
  top: ImportTopItem[];
  skipped: ImportSkippedRule[];
  skipped_files: number;
  /** svn's `global-ignores` in force. */
  rules: string[];
  /** `config` (the user's svn configuration) or `default`. */
  rules_source: "config" | "default";
  no_ignore: boolean;
}
export interface ImportResult {
  revision: number;
  files: number;
  server_message?: string;
  post_commit_warning?: string;
}
export interface ExportResult {
  /** null when a working copy path was exported. */
  revision: number | null;
  files: number;
  dest: string;
}
export interface CopyInWcResult {
  /** The time machine entry that undoes the copy (`svnFileOpUndo`). */
  snapshot_id: string | null;
  from: string;
  /** Where the copy went, relative to the working copy. */
  to: string;
  /** The wanted name was taken: " 2" (or the next free number) was added. */
  renamed: boolean;
}

// ---- access and history (2.4.0): working copy format, client certificates, svn+ssh, history cache and search, issue links ----

/** What the access errors carry on top of kind and message (all optional; present for the kinds named). */
export interface CommandError {
  /** wc_too_old / wc_too_new / a failed upgrade: the working copy's format number. */
  wc_format?: number;
  /** The format the local svn works with (31 for svn 1.8 to 1.14). */
  expected_format?: number;
  /** The svn versions that use `wc_format`, as text ("1.7", "1.8 到 1.14"); absent when unknown. */
  wc_svn_version?: string;
  /** The local svn ("1.14.5"). */
  svn_version?: string;
  /** A failed upgrade (locked, E155004): the svn that made the working copy has to clean up first. */
  needs_old_svn_cleanup?: boolean;
  /** The command to run with that old svn ("svn cleanup"). */
  old_svn_command?: string;
  /** client_cert_required / client_cert_rejected: "https://host:port". */
  server?: string;
  /** client_cert_rejected. */
  reject_reason?: "expired" | "unknown_ca" | "bad_certificate" | "revoked" | "other";
  cert_expired?: boolean;
  /** svn+ssh errors (ssh_host_unknown, ssh_host_changed, ssh_no_key, ssh_key_locked, ssh_auth_failed, ssh_unreachable). */
  ssh_host?: string;
  ssh_user?: string;
  ssh_port?: number;
  /** The command that was run, to show and copy. */
  ssh_command?: string;
  /** What ssh printed on standard error. */
  ssh_output?: string;
  /** The private keys found on this computer (~/.ssh/id_*). */
  key_files?: string[];
}

export type WcFormatState = "ok" | "too_old" | "too_new";

/** `wcFormatCheck`: reads the working copy's format without running svn. */
export interface WcFormat {
  wc_root: string;
  format: number;
  expected_format: number | null;
  svn_version: string | null;
  wc_svn_version: string | null;
  state: WcFormatState;
}

export interface UpgradeResult {
  /** How many "Upgraded 'path'" lines svn printed. */
  upgraded: number;
  format_before: number | null;
  format_after: number | null;
}

/** One saved client certificate (`clientCertList`, `clientCertSet`). */
export interface ClientCertEntry {
  /** "https://host:port". */
  server: string;
  file: string;
  /** The certificate's common name. */
  subject: string;
  issuer: string;
  /** UTC, "YYYY-MM-DDTHH:MM:SSZ". */
  not_before: string;
  not_after: string;
  /** "AA:BB:..." */
  fingerprint_sha1: string;
  /** The passphrase is in the system keychain (true) or asked for each run (false). */
  remember: boolean;
  last_reminded?: string;
  added_at: number;
  /** Negative once it ended. */
  days_left: number;
  expired: boolean;
  /** Ends within 14 days (or ended). */
  expires_soon: boolean;
  file_exists: boolean;
  /** "keychain", "memory" (typed this run) or "ask". */
  passphrase: "keychain" | "memory" | "ask";
}

export interface CertDetails {
  subject: string;
  subject_full: string;
  issuer: string;
  not_before: string;
  not_after: string;
  days_left: number;
  expired: boolean;
  fingerprint_sha1: string;
  has_private_key: boolean;
}

/** `ssh_program` of the settings: "system" (ssh on the path), "openssh" / "tortoiseplink" (a program at `path`) or "custom" (a whole command). */
export interface SshProgram {
  kind: "system" | "openssh" | "tortoiseplink" | "custom";
  path: string | null;
}

export interface SshInfo {
  program: SshProgram;
  /** The program that will run. */
  executable: string;
  found: boolean;
  keys: { path: string; encrypted: boolean }[];
  agent_has_keys: boolean;
  known_hosts: string;
}

export interface SshTestResult {
  ok: boolean;
  host: string;
  user: string | null;
  port: number | null;
  /** The command that was run. */
  command: string;
  /** The key the server accepted, when ssh said. */
  key_used: string | null;
  keys_tried: string[];
}

export interface SshTrustResult {
  /** "trusted" (written to known_hosts) or "already_trusted". */
  state: "trusted" | "already_trusted";
  fingerprint: SshFingerprint;
}

export type HistoryCacheState = "none" | "partial" | "complete";

export interface HistoryCacheStatus {
  state: HistoryCacheState;
  uuid: string;
  root: string;
  /** The cache holds revisions 1 to this. */
  last_rev: number;
  /** The newest revision at the last fill. */
  head_rev: number;
  revision_count: number;
  size_bytes: number;
  updated_at: string | null;
  /** A fill is running now. */
  building: boolean;
}

/** The `history-cache-progress` event. */
export interface HistoryCacheProgress {
  path: string;
  uuid: string;
  done: number;
  total: number;
}

export type HistoryField = "message" | "author" | "path" | "revision";

export interface HistoryRange {
  since_days?: number;
  /** "YYYY-MM-DD", inclusive (UTC days). */
  from_date?: string;
  to_date?: string;
  from_rev?: number;
  to_rev?: number;
}

export interface HistoryHit extends SvnLogEntry {
  /** Which fields matched. */
  matched: HistoryField[];
  /** The changed paths that matched. */
  matched_paths: string[];
}

export interface HistorySearchResult {
  source: "cache" | "server";
  hits: HistoryHit[];
  /** Matches in the range (cache only). */
  total: number | null;
  /** Matches outside the range (cache only). */
  outside_range: number | null;
  /** Every revision was looked at (a server search stops once the page is full). */
  complete: boolean;
  scanned_rev: number | null;
  scanned: number;
  found: number;
  elapsed_ms: number;
  cache: HistoryCacheStatus;
  /** The query is a revision number ("4790", "r4790"). */
  revision_query: number | null;
}

/** The `history-search-batch` event of a search on the server. */
export interface HistorySearchBatch {
  search_id: string | null;
  hits: HistoryHit[];
  scanned_rev: number;
  scanned: number;
}

/** What links an issue number: the address and how the number is found. */
export interface BugtraqRule {
  /** With %BUGID% where the number goes. */
  url: string;
  /** One regex, or two (the first finds the phrase, the second the numbers inside it). */
  logregex: string[];
  message?: string;
  /** Confirm once before a commit without an issue number. */
  warn_if_no_issue: boolean;
}

/** A rule typed in on this computer. */
export interface BugtraqManualRule {
  format: "hash" | "bracket" | "prefix" | "custom";
  prefix?: string | null;
  regex?: string | null;
  url: string;
}

export interface BugtraqRepoRule extends BugtraqRule {
  /** The folder the properties are on, relative to the working copy ("." for its root). */
  set_on: string;
}

export interface BugtraqRules {
  /** Where the rule in use comes from; the repository's wins. */
  source: "repo" | "manual" | "none";
  rule: BugtraqRule | null;
  repo: BugtraqRepoRule | null;
  manual: BugtraqManualRule | null;
  /** Why the rule cannot match (a regex that cannot be compiled). */
  error: string | null;
}

/** One issue number found in a message. `start` / `end` are UTF-16 code units (JavaScript string indexes). */
export interface BugtraqMatch {
  start: number;
  end: number;
  byte_start: number;
  byte_end: number;
  /** The text that is the link. */
  text: string;
  id: string;
  /** The address with the number put in. */
  url: string;
}

export interface AppSettings {
  ssh_program?: SshProgram;
  /** Rules typed in on this computer, by working copy root. */
  bugtraq_manual?: Record<string, BugtraqManualRule>;
}

// ---- images, timeline, command log, terminal, quick look (2.5.0) ----

export interface CommandError {
  /** tool_not_found of the terminal: the terminals that can be used instead (ids). */
  candidates?: string[];
  /** tool_not_found of the terminal: the name of the one that is missing. */
  tool?: string;
}

export interface AppSettings {
  /** How long the command log keeps records without a note. */
  cmdlog_retention_days?: 7 | 30 | 90;
  /** The terminal "open in terminal" uses; null is the platform default. */
  terminal_app?: TerminalId | null;
}

export type TerminalId = "terminal" | "iterm" | "windows_terminal" | "powershell" | "cmd";

/** Where one side of an image comparison comes from: the file on disk, its pristine copy, a revision of it (through the working copy) or an address. */
export type ImageSource = "WORKING" | "BASE" | number | { url: string; rev?: number | null };

export type ImageFormat = "png" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "svg" | "psd" | "tiff" | "unknown";

export interface ImageSide {
  /** False when the file did not exist on this side (a new or deleted image). */
  present: boolean;
  /** What the file header says it is. */
  format: ImageFormat;
  /** What the file name claims, when it claims an image format. */
  name_format: ImageFormat | null;
  /** The name says one format and the header another. */
  format_mismatch: boolean;
  /** Size of the file in bytes. */
  size: number;
  width: number | null;
  height: number | null;
  /** The app can show it (PNG, JPEG, GIF, WebP, SVG, BMP, ICO). */
  previewable: boolean;
  /** `base64` holds a smaller picture than the file (longer side over 4096 or file over 40 MB). */
  resized: boolean;
  shown_width: number | null;
  shown_height: number | null;
  mime: string | null;
  base64: string | null;
}

export interface ImageVersions {
  left: ImageSide;
  right: ImageSide;
  /** Both sides exist and are different formats. */
  formats_differ: boolean;
  name: string;
}

export interface TimelineTarget {
  /** A path relative to the working copy. */
  path?: string;
  /** Or a repository address. */
  url?: string;
  /** Continue a lane: `next_path`, `next_peg` and `root` of the last answer. */
  before_path?: string;
  peg?: number;
  root?: string;
}

export interface TimelineCopyFrom {
  path: string;
  rev: number;
}

export interface TimelinePoint {
  rev: number;
  author: string;
  date: string;
  /** The first line of the commit message. */
  message: string;
  action: "add" | "modify" | "replace" | "rename" | "copy" | "delete";
  /** The path of the target in this revision (repository path). */
  path: string;
  kind: "file" | "dir" | "";
  old_path: string | null;
  copy_from: TimelineCopyFrom | null;
}

export interface TimelineLane {
  target: string;
  name: string;
  repo_path: string;
  url: string;
  root: string;
  kind: string;
  /** Newest first. */
  points: TimelinePoint[];
  renames: { rev: number; old_path: string; new_path: string }[];
  copies: { rev: number; path: string; from_path: string; from_rev: number }[];
  deletions: { rev: number; path: string }[];
  has_more: boolean;
  /** To read older commits: `before_rev` = next_before, target `before_path` = next_path, `peg` = next_peg. */
  next_before: number | null;
  next_path: string | null;
  next_peg: number | null;
  from_cache: boolean;
  /** The cache was used but the newest commits could not be asked for. */
  cache_stale: boolean;
  /** Why this lane has nothing (the path is not in the repository, ...). */
  error: string | null;
}

export interface CmdLogFilter {
  /** Only calls made in this working copy (its root). */
  wc?: string;
  /** Searched in the command, the output, the note and the working copy. */
  query?: string;
  result?: "all" | "ok" | "failed" | "cancelled" | "running" | "slow";
}

export interface CmdLogItem {
  id: number;
  started_ms: number;
  /** null while the call runs. */
  duration_ms: number | null;
  wc: string | null;
  cwd: string | null;
  subcommand: string;
  /** The masked command line. */
  command: string;
  result: "ok" | "failed" | "cancelled" | "running";
  has_note: boolean;
  /** Size of binary output that was not stored. */
  binary_size: number | null;
}

export interface CmdLogEntry extends CmdLogItem {
  /** The masked arguments, including the ones OpenSvn adds (`--non-interactive`). */
  args: string[];
  stdout: string;
  stderr: string;
  /** The output was longer than 64 KB and cut. */
  truncated: boolean;
  note: string;
}

export interface CmdLogPage {
  items: CmdLogItem[];
  total: number;
}

export interface CmdLogStats {
  count: number;
  size_bytes: number;
}

export interface TerminalInfo {
  id: TerminalId;
  name: string;
  available: boolean;
}

export interface TerminalList {
  terminals: TerminalInfo[];
  /** What is used when nothing is chosen; null when no terminal was found. */
  default: TerminalId | null;
}

export interface TerminalOpened {
  app: TerminalId;
  name: string;
  dir: string;
}

export interface FilePreview {
  kind: "text" | "image" | "pdf" | "other";
  path: string;
  name: string;
  size: number;
  mime: string | null;
  /** kind text: the beginning of the file. */
  text: string | null;
  /** The file is longer than the text shown. */
  truncated: boolean;
}

export interface QuickLookExported {
  path: string;
  name: string;
  size: number;
}

// ---- update preflight (2.5.0) ----
export type PreflightChoice = "local" | "server" | "later";
export type PreflightHint =
  | "text"
  | "binary"
  | "property"
  | "local_edit_server_delete"
  | "local_delete_server_edit"
  | "both_added";
export interface IncomingCommit {
  revision: number;
  author: string;
  date: string;
  /** First line of the commit message. */
  summary: string;
}
export interface PreflightFile {
  /** Relative to the working copy root. */
  path: string;
  /** same_name_added: the file is new here and the server adds one with the same name. */
  local_status: "modified" | "deleted" | "property" | "same_name_added";
  server_action: "modified" | "deleted" | "added" | "replaced" | "property";
  /** null when lines cannot be counted (binary, too big). */
  local_added: number | null;
  local_removed: number | null;
  binary: boolean;
  hint: PreflightHint;
  /** The hint is a tree conflict. */
  tree: boolean;
  /** Text: both sides changed the same place (svn will almost surely conflict). false: changes are apart, svn most likely merges them. Binary / property / tree: always true. The list is sorted overlapping first. */
  overlap: boolean;
  /** Server commits after the file's revision, newest first (at most 20). */
  incoming: IncomingCommit[];
  incoming_total: number;
  choices: PreflightChoice[];
}
export interface Preflight {
  /** The revision an update would go to (the newest now). */
  target: number;
  base: number;
  files: PreflightFile[];
  /** Other files the update would change; can be a little high (directories are not told apart). */
  other_incoming: number;
  /** Conflicts still open now; the update skips them. */
  old_conflicts: { count: number; paths: string[] };
}
export interface ChoiceNote {
  path: string;
  message: string;
}
export interface UpdateChoicesResult {
  revision: number;
  changed: number;
  /** Chosen "local" and in conflict after the update: the local version was kept. */
  kept_local: string[];
  /** Chosen "server": local version trashed, file equals the server's. */
  took_server: string[];
  still_conflicted: string[];
  /** Files changed by the update that had no choice. */
  plain_updated: number;
  trashed: number;
  notes: ChoiceNote[];
  /** Same as svnUpdate: the update snapshot for "undo update", and the "stay at rN" note. */
  snapshot_id?: string | null;
  pinned_revision?: number | null;
}
export interface AppSettings {
  /** Look for files the server would conflict with before an update (default on). */
  update_preflight?: boolean;
}

/** A `[/path]` section moved to `[repo:/path]`; `changed` lists accounts whose access there differs. */
export interface AuthzMoved {
  text: string;
  changed: { user: string; before: AuthzRule["access"]; after: AuthzRule["access"] }[];
}

export interface CommandError {
  /** authz_denied of a read: the account the refused request was sent with (set by runWithAuth). */
  account?: string;
}

// ---- hooks directory, commit rules, post-commit message (2.8.0) ----
export interface HookFault {
  /** The script's path on the server. */
  path: string;
  script: string;
  program: string | null;
  missing: boolean;
}
export interface HooksReplaced {
  replaced: string[];
  failed: { name: string; error: string }[];
  files: HookFiles;
}
export interface HookEntry {
  name: string;
  /** The hook this file belongs to (`pre-commit`, `pre-commit.local`). */
  hook: string | null;
  kind: "standard" | "opensvn" | "original" | "template" | "backup" | "other";
  exists: boolean;
  size: number | null;
  modified: number | null;
  enabled: boolean;
  disabled: boolean;
  executable: boolean | null;
  text: boolean;
  editable: boolean;
  deletable: boolean;
  symlink: boolean;
  opensvn: boolean;
  /** Still the SVN sample, byte for byte apart from line endings: it would fail. */
  sample: boolean;
}
export interface HookFiles {
  platform: "unix" | "windows";
  hooks_dir: string;
  files: HookEntry[];
}
export interface HookContent {
  name: string;
  exists: boolean;
  content: string | null;
  sha256: string | null;
  size: number;
  editable: boolean;
  reason: string | null;
  newline: "lf" | "crlf";
  bom: boolean;
}
export interface HookSyntaxError {
  line: number | null;
  message: string;
  source: string | null;
}
export interface HookCheck {
  checkable: boolean;
  ok: boolean;
  reason: string | null;
  errors: HookSyntaxError[];
  warnings: string[];
}
export interface HookFilePreview {
  name: string;
  exists: boolean;
  base_sha256: string | null;
  changed: boolean;
  diff: string;
  check: HookCheck;
}
export interface HookSaveResult {
  saved: boolean;
  check: HookCheck;
  sha256: string | null;
  backup: string | null;
}
export interface HookBackup {
  id: string;
  size: number | null;
  /** YYYYMMDD-HHMMSS, server time. */
  created: string;
}
export interface HookRulesConfig {
  require_message: { enabled: boolean; min_chars: number; message: string };
  ticket: { enabled: boolean; format: string; regex: boolean; message: string };
  max_file_size: { enabled: boolean; max_bytes: number; message: string };
  forbidden_extensions: { enabled: boolean; extensions: string[]; message: string };
}

// ---- 钩子可视化（2.12） ----
/** `"zhou.mh"` or `"@release"` (a group). */
export type HookPrincipal = string;
export interface HookPeriod {
  /** 1 = Monday … 7 = Sunday, not empty. */
  days: number[];
  start: string;
  /** May be "24:00"; before `start` means the next day; never equal to it. */
  end: string;
}
export interface HookAccessRule {
  /** Who may act during the restricted time; empty = nobody. */
  allowed: HookPrincipal[];
  exceptions: HookPrincipal[];
  /** Empty = restricted at any time. */
  periods: HookPeriod[];
  message: string;
}
export interface HookDirRule extends HookAccessRule {
  id: string;
  enabled: boolean;
  name: string;
  /** "/" is the whole repository. */
  path: string;
  /** false: the folder itself and its direct children. */
  recursive: boolean;
}
export type StartCommitCfg = HookAccessRule;
export interface PreCommitCfg {
  rules: HookRulesConfig;
  /** null = the merge check is off. */
  guard: HookConfig | null;
  dirs: HookDirRule[];
}
export interface RevpropCfg {
  mode: "own" | "listed" | "own_or_listed";
  allowed: HookPrincipal[];
  message: string;
}
export interface PreLockCfg {
  /** Empty = everyone. */
  allowed: HookPrincipal[];
  /** `paths` and `extensions` both empty = every file; both filled = both must match. */
  paths: string[];
  extensions: string[];
  forbid_steal: boolean;
  steal_exceptions: HookPrincipal[];
  message: string;
}
export interface PreUnlockCfg {
  /** Restrict breaking other people's locks. */
  restrict: boolean;
  allowed: HookPrincipal[];
  message: string;
}
export interface HookNotify {
  enabled: boolean;
  /** A secret: never shown in full unless it is being edited, never logged. */
  url: string;
}
export interface PostCommitCfg {
  message_enabled: boolean;
  message: string;
  notify: HookNotify;
}
export interface PostRevpropCfg {
  log: boolean;
  notify: HookNotify;
}
/** post-lock and post-unlock. */
export type PostLockCfg = PostRevpropCfg;
export interface HookCfgs {
  "start-commit": StartCommitCfg;
  "pre-commit": PreCommitCfg;
  "pre-revprop-change": RevpropCfg;
  "pre-lock": PreLockCfg;
  "pre-unlock": PreUnlockCfg;
  "post-commit": PostCommitCfg;
  "post-revprop-change": PostRevpropCfg;
  "post-lock": PostLockCfg;
  "post-unlock": PostLockCfg;
}
export type HookName = keyof HookCfgs;
export type HookState = "active" | "no_rule" | "error" | "sample" | "manual" | "custom" | "disabled" | "none";
export interface HookForm {
  hook: HookName;
  state: HookState;
  config: HookCfgs[HookName] | null;
  defaults: HookCfgs[HookName];
  /** The `xxx.local` that runs after the rules. */
  local_script: string | null;
  /** OpenSvn files edited by hand. */
  modified: string[];
  error: { file: string; line: number | null; message: string } | null;
  permission_issues: string[];
  last_notify: { ok: boolean; time: string; error: string | null } | null;
}
export interface HookForms {
  platform: "unix" | "windows";
  /** Always the nine standard hooks. */
  hooks: HookForm[];
  users: { name: string; enabled: boolean }[];
  /** `members` has nested groups already expanded. */
  groups: { name: string; members: string[] }[];
  /** The accounts or the permission file could not be read. */
  accounts_error: string | null;
  /** e.g. "2026-12-23T14:35:00+08:00". */
  server_time: string;
}
export interface HookFormChanged {
  saved: boolean;
  needs_confirm: boolean;
  modified: string[];
  forms: HookForms;
}
export type HookTryOp = "commit" | "revprop" | "lock" | "unlock";
export interface HookTryInput {
  op: HookTryOp;
  user: string;
  /** 1 = Monday … 7 = Sunday. */
  day: number;
  time: string;
  paths: string[];
  steal?: boolean;
  rev?: number;
}
export type HookTryVerdict = "pass" | "refuse" | "error" | "unknown";
export interface HookTryStep {
  hook: string;
  script: string;
  result: HookTryVerdict | "skipped" | "none";
  rule: string | null;
  note: string | null;
}
export interface HookTryResult {
  verdict: HookTryVerdict;
  /** What the client on the other side sees, svn's own lines included. */
  output: string;
  steps: HookTryStep[];
}
export interface HookLog {
  /** Newest first. */
  lines: string[];
  truncated: boolean;
  path: string;
}

// ---- 账号停用、个人权限、备注、仓库检查（2.8） ----
export interface AccountState {
  name: string;
  disabled: boolean;
  /** `use-sasl` repositories: they do not read passwd. */
  sasl_repos: string[];
}

export interface AccessSource {
  section_path: string;
  /** `repo` = `[name:/path]`, `global` = `[/path]`. */
  scope: "repo" | "global";
  rules: AuthzRule[];
}
export interface PathAccess {
  path: string;
  access: "rw" | "r" | "";
  source: AccessSource | null;
  /** authz has a `[this repository:/path]` section, not only `[/path]`. */
  own_section: boolean;
  /** Set by the page: the repository has no such path in HEAD. */
  missing?: boolean;
}
export interface RepoAccess {
  repo: string;
  /** `server_conf`: the repository does not use the shared authz file. */
  judged_by: "authz" | "server_conf";
  access: "rw" | "r" | "";
  summary: "mixed" | "rw" | "r" | "none";
  source: AccessSource | null;
  paths: PathAccess[];
  auth_access: string;
  anon_access: string;
  authz_db: string | null;
  uses_passwd: boolean;
  sasl: boolean;
}
export interface UserAccess {
  name: string;
  disabled: boolean;
  repos: RepoAccess[];
}

export type NoteKind = "user" | "repo";
export interface Notes {
  users: Record<string, string>;
  repos: Record<string, string>;
  warning: string | null;
}

export interface VerifyResult {
  /** Seconds since 1970. */
  time: number;
  ok: boolean;
  revisions: number;
  failed_revisions: number[];
  message: string;
  duration_secs: number;
}
export interface VerifyReport extends VerifyResult {
  repo: string;
  id: string | null;
  save_error: string | null;
}
export interface VerifyProgress {
  node: string;
  repo: string;
  /** The backup being checked; null for the repository itself. */
  id: string | null;
  phase: "start" | "verify" | "done";
  revision: number;
  total: number;
}
export interface RunningCheck {
  repo: string;
  id: string | null;
  revision: number;
  total: number;
  started: number;
  cancelling: boolean;
}
export interface VerifyStatus {
  running: RunningCheck[];
  repos: Record<string, VerifyResult>;
  backups: Record<string, Record<string, VerifyResult>>;
}

// ---- scheduled backup on the server, repository export / import (core/src/server/{cron,dump}.rs) ----
export interface SchedulePlan {
  /** Server time, `HH:MM`. */
  time: string;
  /** 0 = Sunday .. 6 = Saturday; empty means every day. */
  weekdays: number[];
  keep: number;
}
export interface ScheduleRepoResult {
  repo: string;
  ok: boolean;
  id: string | null;
  error: string | null;
}
export interface ScheduleLastRun {
  started: number;
  finished: number | null;
  trigger: string;
  error: string | null;
  repos: ScheduleRepoResult[];
}
export interface ScheduleStatus {
  installed: boolean;
  stale: boolean;
  stale_reasons: string[];
  time: string | null;
  weekdays: number[];
  keep: number | null;
  script_dir: string | null;
  next_run: number | null;
  next_run_text: string | null;
  missed: boolean;
  missed_at: number | null;
  running: boolean;
  running_repo: string | null;
  last_run: ScheduleLastRun | null;
  cron: { available: boolean; allowed: boolean; daemon: "running" | "stopped" | "unknown"; reason: string | null };
  timezone: { name: string; offset: string; now: number; now_text: string };
}
export interface SchedulePreview {
  script_path: string;
  script: string;
  conf_path: string;
  conf: string;
  crontab_before: string;
  crontab_after: string;
}
export interface ScheduleProgress {
  node: string;
  phase: "start" | "ok" | "fail" | "done";
  repo: string | null;
  line: string;
}
export type FilePlace = "local" | "server";
export interface DumpParams {
  repo: string;
  target: FilePlace;
  path: string;
  from: number | null;
  to: number | null;
  deltas: boolean;
  overwrite: boolean;
}
export interface LoadParams {
  repo: string;
  source: FilePlace;
  path: string;
  newUuid: boolean;
  bypassPropValidation: boolean;
}
export interface DumpProgress {
  node: string;
  repo: string;
  op: "dump" | "load";
  phase: "start" | "run" | "done";
  revision: number;
  /** Export: the first version to write. */
  from: number;
  total: number;
  bytes: number;
  total_bytes: number;
}
export interface DumpResult {
  path: string;
  target: FilePlace;
  bytes: number;
  revision_from: number;
  revision_to: number;
  warnings: string[];
}
export interface LoadCheck {
  bytes: number;
  first_revision: number | null;
  uuid: string | null;
  format: number | null;
  problem: "not_dump" | "compressed" | "incremental" | null;
  message: string | null;
}
export interface DumpJob {
  node: string;
  repo: string;
  op: "dump" | "load";
  path: string;
  place: FilePlace;
  running: boolean;
  cancelling: boolean;
  started: number;
  revision: number;
  /** Export: the first version to write. */
  from: number;
  total: number;
  bytes: number;
  total_bytes: number;
  result: unknown;
  error: CommandError | null;
}

// ---------- 2.9：批量导入账号、复制权限到其他仓库 ----------
export type UserImportStatus = "new" | "existing" | "invalid" | "duplicate";
export interface UserImportRow {
  line: number;
  /** Empty when the cell is not safe to show. */
  name: string;
  status: UserImportStatus;
  reason: string | null;
  password: "given" | "generate" | null;
  groups: string[];
  add_groups: string[];
  note: string;
  add_note: boolean;
  disabled: boolean;
}
export interface UserImportPreview {
  rows: UserImportRow[];
  counts: Record<UserImportStatus, number>;
  has_header: boolean;
  ignored_columns: string[];
  new_groups: string[];
  new_groups_for_existing: string[];
  passwd_sha256: string;
  authz_sha256: string;
  authz_errors: { line: number; message: string }[];
  sasl_repos: string[];
  max_rows: number;
  max_bytes: number;
}
export interface UserImportResult {
  created: { line: number; name: string; password: string; generated: boolean; groups: string[] }[];
  existing: { line: number; name: string; action: "skipped" | "updated" | "unchanged"; added_groups: string[]; added_note: boolean; disabled: boolean }[];
  skipped_invalid: number[];
  skipped_duplicate: number[];
  groups_created: string[];
  sasl_repos: string[];
}
export type CopyMode = "replace" | "merge";
export type CopyPrefer = "target" | "source";
export interface CopyChange {
  path: string;
  principal: string;
  kind: "added" | "modified" | "removed";
  before: string | null;
  after: string | null;
}
export interface CopyTarget {
  repo: string;
  uses_authz: boolean;
  changes: CopyChange[];
  missing_paths: string[];
  cleared: boolean;
  locked: boolean;
}
export interface CopyPreview extends AuthzPreview {
  source: string;
  mode: CopyMode;
  prefer: CopyPrefer;
  source_has_rules: boolean;
  shared_sections: { path: string; rules: AuthzRule[] }[];
  targets: CopyTarget[];
  needs_confirm_clear: boolean;
  case_mismatch_sections: string[];
  base_sha256: string;
  text: string;
}
export interface CopyParams {
  node: string;
  source: string;
  targets: string[];
  mode: CopyMode;
  prefer: CopyPrefer;
}
export interface CopyResult {
  sha256: string;
  backup: string | null;
  targets: CopyTarget[];
}
