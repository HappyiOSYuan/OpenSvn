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
  /** A change group with this name already exists. */
  | "duplicate_name"
  | "other";

export interface CertInfo {
  host: string;
  fingerprint: string;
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
}

export interface DiffLine {
  kind: "ctx" | "del" | "add";
  old_no: number | null;
  new_no: number | null;
  text: string;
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
}
export interface IncomingCount {
  base: number;
  head: number;
  count: number;
}
export interface CommitResult {
  revision: number;
  /** Committing a change group: files with changes still in it afterwards. */
  changelist_remaining?: number;
}

export interface WorkspaceEntry {
  path: string;
  name: string;
  added_at: number;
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
}
export interface SvnLogEntry {
  revision: number;
  author: string;
  date: string;
  message: string;
  changed_paths: SvnLogPath[];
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
export type SnapshotKind = "revert" | "delete_unversioned" | "conflict" | "tree_conflict" | "update" | "restore";

export interface SnapshotUpdateInfo {
  from_rev: number;
  to_rev: number;
  /** Paths the update was run on (relative to the working copy). */
  targets: string[];
  /** Files with local changes before the update. */
  local_changed: number;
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
  /** True only for the newest update snapshot that has not been undone. */
  undoable: boolean;
  undone: boolean;
  /** Paths of all files, for filtering by name. */
  paths: string[];
  update: SnapshotUpdateInfo | null;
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
