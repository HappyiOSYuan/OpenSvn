import { forgetLogin } from "./authSession";
import { invoke, listen, type UnlistenFn } from "./bridge";
import type {
  AppInfo,
  AppSettings,
  Preflight,
  PreflightChoice,
  UpdateChoicesResult,
  BlameLine,
  CmdLogEntry,
  CmdLogFilter,
  CmdLogPage,
  CmdLogStats,
  FilePreview,
  ImageSource,
  ImageVersions,
  QuickLookExported,
  TerminalList,
  TerminalOpened,
  TimelineLane,
  TimelineTarget,
  BlockChoice,
  BranchCreateParams,
  BranchCreateResult,
  CommandError,
  ChangelistAddResult,
  ChangelistDeleteResult,
  ChangelistInfo,
  ChangelistRemoveResult,
  ChangelistRenameResult,
  CachedStatus,
  FastStatus,
  CommitResult,
  ConflictDetail,
  Credentials,
  DiffFile,
  DeleteFilesResult,
  DiffStat,
  DirItem,
  FileOpUndoResult,
  IgnoreMode,
  IgnoreChange,
  IgnoreResult,
  ItemDetail,
  LockInfo,
  LockOutcome,
  MoveResult,
  PropResult,
  RenameCandidate,
  IncomingCount,
  InstallLogLine,
  MergePrecheck,
  MessageEntry,
  MergePreview,
  MergeResult,
  MergeUndoResult,
  CompareResult,
  CompareSide,
  RelocateCheck,
  RelocateResult,
  RestoreMode,
  RestoreOptions,
  RestoreRevResult,
  RestoreUndoResult,
  RevertPreview,
  RevertPrecheck,
  RevertResult,
  PrecommitReport,
  RepoBranches,
  RepoLayout,
  RepoListEntry,
  ResolveAccept,
  ResolveResult,
  RestoreChoice,
  RestoreResult,
  RevisionFile,
  SavedAccount,
  SnapshotClearReport,
  SnapshotDetail,
  SnapshotPreviewMode,
  SnapshotRef,
  SnapshotSummary,
  SnapshotUsage,
  StashApplyResult,
  StashDetail,
  StashSaveResult,
  StashSummary,
  SvnDetection,
  SvnInfo,
  SvnLogEntry,
  SvnProgress,
  TransferEvent,
  SvnStatus,
  SwitchResult,
  SwitchUndoResult,
  TreeChoice,
  TreeResolveResult,
  UndoUpdateResult,
  UpdateResult,
  WcStatusDelta,
  WorkspaceEntry,
} from "./types";

import type {
  ChangeGroup,
  DiffOptions,
  ExtMergeResult,
  ExtToolOpened,
  ExtToolsReport,
  HunkReverted,
  PatchApplied,
  PatchCreated,
  PatchPreview,
  PatchSource,
  PatchUndone,
  RejectsCleaned,
} from "./types";

export type * from "./types";

/** The backend rejects with the serialized CommandError; plain strings are wrapped. */
export function toCommandError(e: unknown): CommandError {
  if (e && typeof e === "object" && "kind" in e && "message" in e) return e as CommandError;
  return { kind: "other", code: null, message: typeof e === "string" ? e : String(e) };
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  try {
    return await invoke<T>(cmd, args);
  } catch (e) {
    throw toCommandError(e);
  }
}

// ---- environment ----
export const svnDetect = () => call<SvnDetection>("svn_detect");
export const svnSetCustomPath = (path: string) => call<SvnDetection>("svn_set_custom_path", { path });
export const svnInstallBrew = () => call<number | null>("svn_install_brew");
export const appInfo = () => call<AppInfo>("app_info");
export const settingsGet = () => call<AppSettings>("settings_get");
export const settingsSet = (patch: Partial<AppSettings>) => call<AppSettings>("settings_set", { patch });

// ---- workspaces ----
export const workspaceList = () => call<WorkspaceEntry[]>("workspace_list");
export const workspaceAdd = (path: string) => call<WorkspaceEntry>("workspace_add", { path });
export const workspaceRemove = (path: string) => call<void>("workspace_remove", { path });
/** Moves a listed working copy to the system trash and takes it off the list. Never deletes. */
export const workspaceTrash = (path: string) => call<void>("workspace_trash", { path });

// ---- working copy ----
export const svnStatus = (path: string) => call<SvnStatus[]>("svn_status", { path });
/** The last full status when it is at most 24 hours old, else null. */
export const svnStatusCached = (path: string) => call<CachedStatus | null>("svn_status_cached", { path });
/** Targeted status of the paths wc.db marks as changed; null when wc.db cannot be used. Tracked items only. */
export const svnStatusFast = (path: string) => call<FastStatus | null>("svn_status_fast", { path });
/** Start / stop the `wc-status-delta` events of a working copy. */
export const wcWatch = (path: string) => call<void>("wc_watch", { path });
export const wcUnwatch = (path: string) => call<void>("wc_unwatch", { path });
export const svnInfo = (path: string) => call<SvnInfo>("svn_info", { path });
/** `baseUrl` (with a revision): `file` is relative to that branch / tag URL and the change is read from the server. */
export const svnDiff = (path: string, file: string, revision?: number | null, force = false, baseUrl?: string | null, credentials?: Credentials, options?: DiffOptions) =>
  call<DiffFile>("svn_diff", { path, file, revision: revision ?? null, force, baseUrl: baseUrl ?? null, credentials: credentials ?? null, options: options ?? null });
export const svnDiffStats = (path: string) => call<DiffStat[]>("svn_diff_stats", { path });
/**
 * Saves a snapshot of what would be lost first (`snapshot_id`); rejects with kind "snapshot_failed"
 * and changes nothing when that fails. `skipSnapshot` runs it without one ("不存快照，仍要还原").
 */
export const svnRevert = (path: string, files: string[], skipSnapshot = false) =>
  call<SnapshotRef>("svn_revert", { path, files, skipSnapshot });
export const svnAdd = (path: string, files: string[]) => call<void>("svn_add", { path, files });
/** Local rule check of the files about to be committed. Cancel it with svnCancel("precommit"). */
export const svnPrecommitCheck = (path: string, files: string[]) =>
  call<PrecommitReport>("svn_precommit_check", { path, files });
export const svnCleanup = (path: string) => call<void>("svn_cleanup", { path });
/** Moves to the trash; saves a snapshot first (files above 50 MB only get their name and size recorded). */
export const svnDeleteUnversioned = (path: string, files: string[], skipSnapshot = false) =>
  call<SnapshotRef>("svn_delete_unversioned", { path, files, skipSnapshot });

// ---- conflicts ----
export const svnConflictDetail = (path: string, file: string) =>
  call<ConflictDetail>("svn_conflict_detail", { path, file });
/** Every block needs a choice. Rejects with kind "other" when the file changed since svnConflictDetail. */
export const svnResolveBlocks = (
  path: string,
  file: string,
  fingerprint: string,
  choices: BlockChoice[],
  skipSnapshot = false,
) => call<SnapshotRef>("svn_resolve_blocks", { path, file, fingerprint, choices, skipSnapshot });
/** With `theirs-full` or `base` a copy of the local version is moved to the system trash first. */
export const svnResolve = (path: string, files: string[], accept: ResolveAccept, skipSnapshot = false) =>
  call<ResolveResult>("svn_resolve", { path, files, accept, skipSnapshot });
/** `svn propset` (multi-line value kept) then `resolve --accept working`. */
export const svnResolveProp = (path: string, target: string, name: string, value: string) =>
  call<void>("svn_resolve_prop", { path, target, name, value });
export const svnResolveTree = (path: string, file: string, choice: TreeChoice, skipSnapshot = false) =>
  call<TreeResolveResult>("svn_resolve_tree", { path, file, choice, skipSnapshot });
export const svnMessageHistory = () => call<MessageEntry[]>("svn_message_history");

// ---- network commands (all accept optional credentials) ----
/** `revision`: svn update -r N; an N older than the newest sets `pinned_revision` ("stay at rN"), updating without it clears it. */
export const svnUpdate = (path: string, credentials?: Credentials, skipSnapshot = false, revision?: number | null) =>
  call<UpdateResult>("svn_update", { path, credentials: credentials ?? null, skipSnapshot, revision: revision ?? null });
export const svnIncomingCount = (path: string, credentials?: Credentials) =>
  call<IncomingCount>("svn_incoming_count", { path, credentials: credentials ?? null });
/** `changelist`: commit one group; `files` is still what gets committed (svn takes those of them that are in the group). */
export const svnCommit = (path: string, files: string[], message: string, credentials?: Credentials, changelist?: string | null) =>
  call<CommitResult>("svn_commit", { path, files, message, changelist: changelist ?? null, credentials: credentials ?? null });

export interface LogQuery {
  limit: number;
  before?: number | null;
  search?: string | null;
  author?: string | null;
  sinceDays?: number | null;
  /** File or directory (relative to the working copy root) whose history is wanted. */
  target?: string | null;
  /** 日期范围，`YYYY-MM-DD`，含当天；和 sinceDays 互不影响。 */
  startDate?: string | null;
  endDate?: string | null;
}
export const svnLog = (path: string, q: LogQuery, credentials?: Credentials) =>
  call<SvnLogEntry[]>("svn_log", {
    path,
    limit: q.limit,
    before: q.before ?? null,
    search: q.search ?? null,
    author: q.author ?? null,
    sinceDays: q.sinceDays ?? null,
    target: q.target ?? null,
    startDate: q.startDate ?? null,
    endDate: q.endDate ?? null,
    credentials: credentials ?? null,
  });
export const svnIncomingLog = (path: string, target?: string | null, credentials?: Credentials) =>
  call<SvnLogEntry[]>("svn_incoming_log", { path, target: target ?? null, credentials: credentials ?? null });
/** `baseUrl`: paths come back relative to that branch / tag URL instead of the working copy. */
export const svnRevisionFiles = (path: string, revision: number, credentials?: Credentials, baseUrl?: string | null) =>
  call<RevisionFile[]>("svn_revision_files", { path, revision, baseUrl: baseUrl ?? null, credentials: credentials ?? null });
export const svnBlame = (path: string, file: string, revision?: number | null, credentials?: Credentials, baseUrl?: string | null) =>
  call<BlameLine[]>("svn_blame", { path, file, revision: revision ?? null, baseUrl: baseUrl ?? null, credentials: credentials ?? null });

export const svnCheckout = (
  url: string,
  dest: string,
  revision?: number | null,
  credentials?: Credentials,
) => call<{ revision: number }>("svn_checkout", { url, dest, revision: revision ?? null, credentials: credentials ?? null });
/** Resolves with whether an operation was running. `op` is "checkout", "update", "precommit", "restore", "undo_update", "stash", "switch", "undo_switch" or "merge". */
export const svnCancel = (op: string) => call<boolean>("svn_cancel", { op });
export const svnTrustCert = (host: string, fingerprint: string, permanent: boolean) =>
  call<void>("svn_trust_cert", { host, fingerprint, permanent });

export const svnAuthList = () => call<SavedAccount[]>("svn_auth_list");
export const svnAuthRemove = async (realm: string, username: string) => {
  await call<void>("svn_auth_remove", { realm, username });
  forgetLogin(realm);
};

// ---- snapshots (time machine) ----
/** The working copy's snapshots, newest first. */
export const snapshotList = (path: string) => call<SnapshotSummary[]>("snapshot_list", { path });
export const snapshotDetail = (path: string, id: string) => call<SnapshotDetail>("snapshot_detail", { path, id });
/** `then`: the snapshot against the base revision of that time; `current`: the current file against the snapshot. */
export const snapshotPreview = (path: string, id: string, file: string, mode: SnapshotPreviewMode) =>
  call<DiffFile>("snapshot_preview", { path, id, file, mode });
/**
 * Writes the files back. A file changed after the operation is skipped ("keep", the default) unless
 * `choices[file]` is "overwrite", which saves the current content as a new snapshot first.
 * Cancel with svnCancel("restore").
 */
export const snapshotRestore = (path: string, id: string, files: string[], choices: Record<string, RestoreChoice> = {}) =>
  call<RestoreResult>("snapshot_restore", { path, id, files, choices });
/** Only the newest update snapshot; rejects with kind "has_conflicts" while conflicts are open. Cancel with svnCancel("undo_update"). */
export const snapshotUndoUpdate = (path: string, id: string, credentials?: Credentials) =>
  call<UndoUpdateResult>("snapshot_undo_update", { path, id, credentials: credentials ?? null });
export const snapshotDelete = (path: string, id: string) => call<void>("snapshot_delete", { path, id });
export const snapshotClearAll = () => call<SnapshotClearReport>("snapshot_clear_all");
export const snapshotUsage = () => call<SnapshotUsage>("snapshot_usage");

// ---- change groups (changelists) ----
/** Groups with files in svn, plus the empty ones kept by OpenSvn. */
export const changelistList = (path: string) => call<ChangelistInfo[]>("changelist_list", { path });
/** An empty group; rejects with kind "duplicate_name" when the name is taken. */
export const changelistCreate = (path: string, name: string) => call<string>("changelist_create", { path, name });
/** Directories and untracked files are skipped (reported); files from another group are moved (reported). */
export const changelistAdd = (path: string, name: string, files: string[]) =>
  call<ChangelistAddResult>("changelist_add", { path, name, files });
export const changelistRemove = (path: string, files: string[]) => call<ChangelistRemoveResult>("changelist_remove", { path, files });
/** Rejects with kind "duplicate_name" when `to` is taken. */
export const changelistRename = (path: string, from: string, to: string) =>
  call<ChangelistRenameResult>("changelist_rename", { path, old: from, new: to });
export const changelistDelete = (path: string, name: string) => call<ChangelistDeleteResult>("changelist_delete", { path, name });

// ---- stash ----
/** Empty `name` becomes "贮藏 MM-DD HH:mm". Rejects with kind "snapshot_failed" (nothing changed) when it cannot be stored. Cancel with svnCancel("stash"). */
export const stashSave = (path: string, name: string, files: string[], includeUntracked: boolean) =>
  call<StashSaveResult>("stash_save", { path, name, files, includeUntracked });
export const stashList = (path: string) => call<StashSummary[]>("stash_list", { path });
export const stashDetail = (path: string, id: string) => call<StashDetail>("stash_detail", { path, id });
/** `then`: the stashed change against its base; `current`: the current file against the stash. */
export const stashPreview = (path: string, id: string, file: string, mode: SnapshotPreviewMode = "then") =>
  call<DiffFile>("stash_preview", { path, id, file, mode });
/**
 * Writes files back (all when `files` is empty). A colliding file is kept unless `choices[file]` is "overwrite"
 * (the current content is saved as a snapshot first). With `drop`, the restored files leave the stash and the
 * stash goes when none are left. Cancel with svnCancel("stash").
 */
export const stashApply = (path: string, id: string, files: string[], choices: Record<string, RestoreChoice> = {}, drop = false) =>
  call<StashApplyResult>("stash_apply", { path, id, files, choices, drop });
export const stashDelete = (path: string, id: string) => call<void>("stash_delete", { path, id });

// ---- branches, tags, switch, merge ----
/** Where the working copy sits: project root, trunk / branch / tag / other. */
export const repoLayout = (path: string) => call<RepoLayout>("repo_layout", { path });
/** trunk, branches/* and tags/* with each one's last change; cached until `refresh`. */
export const repoBranches = (path: string, refresh = false, credentials?: Credentials) =>
  call<RepoBranches>("repo_branches", { path, refresh, credentials: credentials ?? null });
/** One level of a repository URL (the repository browser). */
export const repoList = (url: string, credentials?: Credentials) =>
  call<RepoListEntry[]>("repo_list", { url, credentials: credentials ?? null });
/** Does the URL exist at that revision on the server? false for a revision beyond HEAD. */
export const repoRevExists = (url: string, revision: number, credentials?: Credentials) =>
  call<boolean>("repo_rev_exists", { url, revision, credentials: credentials ?? null });
/**
 * svn copy on the server. Rejects with kind "invalid_name", "duplicate_name", "not_found" (parent directory or source
 * missing; pass `parents`) or the usual network / authorization ones. With `switch_after` (branches only) the
 * working copy is switched too; a failed switch is reported in `switch_error`, the copy stays.
 */
export const branchCreate = (p: BranchCreateParams) =>
  call<BranchCreateResult>("branch_create", {
    path: p.path,
    kind: p.kind,
    fromUrl: p.from_url,
    fromRev: p.from_rev,
    toUrl: p.to_url,
    name: p.name ?? null,
    message: p.message,
    parents: p.parents ?? false,
    switchAfter: p.switch_after ?? false,
    credentials: p.credentials ?? null,
  });
/**
 * svn switch. Rejects with kind "has_conflicts" while conflicts are open. Local changes are stored first (snapshot kind
 * "switch"). Cancel with svnCancel("switch"); a switch that stopped half way rejects with `snapshot_id` set.
 */
export const svnSwitch = (path: string, url: string, rev?: number | null, skipSnapshot = false, credentials?: Credentials) =>
  call<SwitchResult>("svn_switch", { path, url, rev: rev ?? null, skipSnapshot, credentials: credentials ?? null });
/** Back to the original URL and revision, local changes written back; changed-later files are kept unless "overwrite". Cancel with svnCancel("undo_switch"). */
export const switchUndo = (path: string, snapshotId: string, choices: Record<string, RestoreChoice> = {}, credentials?: Credentials) =>
  call<SwitchUndoResult>("switch_undo", { path, snapshotId, choices, credentials: credentials ?? null });
/** Revisions of `sourceUrl` not merged into the working copy yet, oldest first. */
export const mergeEligible = (path: string, sourceUrl: string, credentials?: Credentials) =>
  call<SvnLogEntry[]>("merge_eligible", { path, sourceUrl, credentials: credentials ?? null });
export const mergePrecheck = (path: string) => call<MergePrecheck>("merge_precheck", { path });
/** svn merge --dry-run; `revs` (cherry-pick) empty means everything eligible. */
export const mergePreview = (path: string, sourceUrl: string, revs: number[] = [], credentials?: Credentials) =>
  call<MergePreview>("merge_preview", { path, sourceUrl, revs, credentials: credentials ?? null });
/**
 * svn merge. Rejects with "not_clean" or "mixed_revisions" before touching anything. Cancel with svnCancel("merge"):
 * it rejects with kind "cancelled" and `snapshot_id` set, the merged part stays in the working copy (offer mergeUndo).
 */
export const svnMerge = (path: string, sourceUrl: string, revs: number[] = [], credentials?: Credentials) =>
  call<MergeResult>("svn_merge", { path, sourceUrl, revs, credentials: credentials ?? null });
/** svn revert -R . plus deleting what the merge added; stores the current state as a snapshot first. */
export const mergeUndo = (path: string, snapshotId: string) => call<MergeUndoResult>("merge_undo", { path, snapshotId });

// ---- after commit ----
/** What stands in the way of reverting these commits (local changes, mixed revisions, not updated yet, branch creation) plus each commit's details. */
export const svnRevertCommitsPrecheck = (path: string, revisions: number[], credentials?: Credentials) =>
  call<RevertPrecheck>("svn_revert_commits_precheck", { path, revisions, credentials: credentials ?? null });
/** svn merge --dry-run of the reverse merge (newest first); the working copy is not touched. */
export const svnRevertCommitsPreview = (path: string, revisions: number[], credentials?: Credentials) =>
  call<RevertPreview>("svn_revert_commits_preview", { path, revisions, credentials: credentials ?? null });
/**
 * Revert the commits as local changes. Rejects with "not_in_working_copy", "not_clean" or "mixed_revisions" before touching anything.
 * Snapshot kind "revert_commit"; go back with mergeUndo(path, snapshot_id). Cancel with svnCancel("revert_commits").
 */
export const svnRevertCommits = (path: string, revisions: number[], credentials?: Credentials) =>
  call<RevertResult>("svn_revert_commits", { path, revisions, credentials: credentials ?? null });
/** How `target` stands between `revision` and now: normal, renamed (where), deleted (when, who) or absent. */
export const svnRestoreOptions = (path: string, target: string, revision: number, credentials?: Credentials) =>
  call<RestoreOptions>("svn_restore_options", { path, target, revision, credentials: credentials ?? null });
/**
 * Restore a file or directory to `revision`. `mode` only matters for a file renamed since: "current" (default) writes into the
 * file under its new name, "original" adds the old name back with history. A directory must be clean and at one revision.
 * Snapshot kind "restore_rev"; go back with svnRestoreUndo. Cancel with svnCancel("restore_rev").
 */
export const svnRestoreToRevision = (path: string, target: string, revision: number, mode?: RestoreMode, credentials?: Credentials) =>
  call<RestoreRevResult>("svn_restore_to_revision", { path, target, revision, mode: mode ?? null, credentials: credentials ?? null });
export const svnRestoreUndo = (path: string, snapshotId: string) => call<RestoreUndoResult>("svn_restore_undo", { path, snapshotId });
/** Files that differ between revision A and B (a number, or "WORKING" for the working copy) below `target` (default: all). */
export const svnCompare = (path: string, revA: number, revB: CompareSide, target?: string | null, credentials?: Credentials) =>
  call<CompareResult>("svn_compare", { path, target: target ?? null, revA, revB, credentials: credentials ?? null });
/** The diff of one file between A and B ("WORKING" allowed). A conflicted file rejects with "has_conflicts" when B is the working copy. */
export const svnCompareFile = (path: string, target: string, revA: number, revB: CompareSide, credentials?: Credentials, options?: DiffOptions) =>
  call<DiffFile>("svn_compare_file", { path, target, revA, revB, credentials: credentials ?? null, options: options ?? null });
/** Is the new address the same repository (UUID), and which other registered working copies of the old server could change with it. */
export const svnRelocateCheck = (path: string, newUrl: string, credentials?: Credentials) =>
  call<RelocateCheck>("svn_relocate_check", { path, newUrl, credentials: credentials ?? null });
/** svn relocate for the working copy and the chosen `others`. Rejects with "uuid_mismatch" for another repository. No snapshot. */
export const svnRelocate = (path: string, newUrl: string, others: string[] = [], credentials?: Credentials) =>
  call<RelocateResult>("svn_relocate", { path, newUrl, others, credentials: credentials ?? null });

// ---- all files ----
/** The direct children of a directory (`dir` relative to the working copy, "" for the root). Not sorted. Ignored items only with `showIgnored`. */
export const wcListDir = (path: string, dir: string, showIgnored = false) =>
  call<DirItem[]>("wc_list_dir", { path, dir, showIgnored });
/** svn info, all properties and the last commit's message of one item. */
export const wcItemDetail = (path: string, target: string) => call<ItemDetail>("wc_item_detail", { path, target });
/**
 * Lock files. Rejects with kind "locked_by_other" (owner, comment) when somebody else holds the lock, unless `force` steals it.
 * With several targets the call resolves when at least one worked and lists the others in `failed`.
 */
export const svnLock = (path: string, targets: string[], comment = "", force = false, credentials?: Credentials) =>
  call<LockOutcome>("svn_lock", { path, targets, comment, force, credentials: credentials ?? null });
/** Release locks. `force` breaks someone else's lock. A dead token rejects with kind "lock_lost" (it is dropped anyway). */
export const svnUnlock = (path: string, targets: string[], force = false, credentials?: Credentials) =>
  call<LockOutcome>("svn_unlock", { path, targets, force, credentials: credentials ?? null });
/** The lock on one item as the server and this working copy see it (network). */
export const svnLockInfo = (path: string, target: string, credentials?: Credentials) =>
  call<LockInfo>("svn_lock_info", { path, target, credentials: credentials ?? null });
/** What svn:ignore of each parent directory would be before and after (nothing is written). */
export const svnIgnorePreview = (path: string, targets: string[], mode: IgnoreMode) =>
  call<IgnoreChange[]>("svn_ignore_preview", { path, targets, mode });
/** Add to svn:ignore of the parent directories; a snapshot (kind "ignore") is stored first. */
export const svnIgnore = (path: string, targets: string[], mode: IgnoreMode) =>
  call<IgnoreResult>("svn_ignore", { path, targets, mode });
/** Remove the exact line of `target` from its parent's svn:ignore. Rejects with kind "pattern_match" (`patterns`) when only a wildcard covers it. */
export const svnUnignore = (path: string, target: string) => call<IgnoreResult>("svn_unignore", { path, target });
/** Rename or move one item; `to` is the new path relative to the working copy. Rejects with "target_exists" / "invalid_name". Undo with svnFileOpUndo. */
export const svnMove = (path: string, from: string, to: string) => call<MoveResult>("svn_move", { path, from, to });
/** Move items into a directory, each keeping its name. */
export const svnMoveMany = (path: string, sources: string[], destDir: string) =>
  call<MoveResult>("svn_move_many", { path, sources, destDir });
/**
 * Delete items. Local changes or untracked files in the way reject with kind "needs_force" (`items`); repeat with `force` after the
 * user agreed. `keepLocal` leaves the files on disk. Undo with svnFileOpUndo.
 */
export const svnDelete = (path: string, targets: string[], keepLocal = false, force = false) =>
  call<DeleteFilesResult>("svn_delete", { path, targets, keepLocal, force });
/** Undo a snapshot of kind "move" or "delete". */
export const svnFileOpUndo = (path: string, snapshotId: string) => call<FileOpUndoResult>("svn_file_op_undo", { path, snapshotId });
/** Missing / untracked pairs that look like one file renamed in the file manager. */
export const svnRenameCandidates = (path: string) => call<RenameCandidate[]>("svn_rename_candidates", { path });
/** Tell svn the untracked file is the missing one, renamed (its new content is kept). */
export const svnFixRename = (path: string, missing: string, untracked: string) =>
  call<MoveResult>("svn_fix_rename", { path, missing, untracked });
/** Set a property (the value may span lines). Rejects with "invalid_value" for svn:eol-style / svn:executable / svn:needs-lock. */
export const svnPropSet = (path: string, target: string, name: string, value: string) =>
  call<PropResult>("svn_prop_set", { path, target, name, value });
export const svnPropDelete = (path: string, target: string, name: string) =>
  call<PropResult>("svn_prop_delete", { path, target, name });

// ---- events ----
export const onInstallLog = (cb: (line: InstallLogLine) => void): Promise<UnlistenFn> =>
  listen<InstallLogLine>("svn-install-log", cb);
export const onInstallFinished = (cb: (code: number | null) => void): Promise<UnlistenFn> =>
  listen<{ code: number | null }>("svn-install-finished", (p) => cb(p.code));
export const onWcStatusDelta = (cb: (d: WcStatusDelta) => void): Promise<UnlistenFn> =>
  listen<WcStatusDelta>("wc-status-delta", cb);
export const onSvnProgress = (cb: (p: SvnProgress) => void): Promise<UnlistenFn> =>
  listen<SvnProgress>("svn-progress", cb);
/** Exact transfer events of commit / update / checkout: a plan first (which files, how many bytes), then progress. */
export const onTransfer = (cb: (e: TransferEvent) => void): Promise<UnlistenFn> =>
  listen<TransferEvent>("svn-transfer", cb);

// ---- diff options, revert one change, patches, external tools ----
/**
 * Revert one place of a modified text file (`place` from `DiffFile.changes`, `fingerprint` from the same diff).
 * Saves the whole file first (kind "hunk": `snapshotRestore(path, snapshot_id)` brings it back). Rejects with
 * "stale_diff" when the file changed after the diff was read (read it again), "patch_failed" when svn cannot take it out.
 * Needs the diff read WITHOUT options (the places of an ignore-whitespace diff are not the file's).
 */
export const svnRevertHunk = (path: string, target: string, place: ChangeGroup, fingerprint: string) =>
  call<HunkReverted>("svn_revert_hunk", { path, target, hunk: { ...place, fingerprint } });
/** Patch text for local changes, a commit or a comparison, plus the files that cannot go in and suspected secrets. Save the text with `dialog:save-text`. */
export const svnPatchCreate = (path: string, source: PatchSource, git = true, credentials?: Credentials) =>
  call<PatchCreated>("svn_patch_create", { path, source, git, credentials: credentials ?? null });
/** `svn patch --dry-run`: per-file results (offsets, rejected hunks, local changes). `strip` absent: tries 0, 1, 2 and uses the first that matches every file. Nothing changes. */
export const svnPatchPreview = (path: string, patchFile: string, strip?: number | null, reverse = false) =>
  call<PatchPreview>("svn_patch_preview", { path, patchFile, strip: strip ?? null, reverse });
/** Applies the patch after saving the files it changes (kind "patch"). Hunks that do not fit go to `<file>.svnpatch.rej`. Rejects with "patch_failed" when nothing can be applied. */
export const svnPatchApply = (path: string, patchFile: string, strip?: number | null, reverse = false) =>
  call<PatchApplied>("svn_patch_apply", { path, patchFile, strip: strip ?? null, reverse });
/** Undo an applied patch: files come back, what the patch created and its .rej files are deleted. */
export const svnPatchUndo = (path: string, snapshotId: string) => call<PatchUndone>("svn_patch_undo", { path, snapshotId });
/** Move the `.svnpatch.rej` files to the trash (any other name is refused). */
export const svnPatchCleanRejects = (path: string, files: string[]) => call<RejectsCleaned>("svn_patch_clean_rejects", { path, files });
/** Installed external compare / merge tools (only file existence is looked at). */
export const extToolsDetect = () => call<ExtToolsReport>("ext_tools_detect");
/** Check a custom command; rejects with "invalid_value" (message ready to show). */
export const extToolValidate = (command: string, kind: "diff" | "merge") => call<void>("ext_tool_validate", { command, kind });
/**
 * Open a file's difference in the chosen tool (or `tool`: an id or "custom"), without waiting. Working copy: BASE against the file itself;
 * `rev`: that commit; `revA` / `revB`: a comparison. Rejects with "tool_not_found" when no tool is chosen or it is gone.
 */
export const extToolDiff = (
  path: string,
  target: string,
  opts: { rev?: number | null; revA?: number | null; revB?: CompareSide | null; tool?: string | null; credentials?: Credentials } = {},
) =>
  call<ExtToolOpened>("ext_tool_diff", {
    path,
    target,
    rev: opts.rev ?? null,
    revA: opts.revA ?? null,
    revB: opts.revB ?? null,
    tool: opts.tool ?? null,
    credentials: opts.credentials ?? null,
  });
/** Three-way merge of a text conflict in an external tool; resolves when the tool is closed. The conflict is NOT marked resolved: call `svnResolveWorking`. */
export const extToolMerge = (path: string, target: string, tool?: string | null) =>
  call<ExtMergeResult>("ext_tool_merge", { path, target, tool: tool ?? null });
/** "Try it" for a custom command: opens it on sample files. */
export const extToolTry = (command: string, kind: "diff" | "merge") => call<ExtToolOpened>("ext_tool_try", { command, kind });
/** Mark conflicts resolved with the working file as it is (`svn resolve --accept working`, no snapshot). */
export const svnResolveWorking = (path: string, files: string[]) => call<ResolveResult>("svn_resolve_working", { path, files });

// ---- repository browser (2.3.0) ----
import type {
  CheckoutDepth,
  CopyInWcResult,
  DepthResult,
  ExportResult,
  ImportPreview,
  ImportResult,
  RepoBookmark,
  RepoBookmarkAdded,
  RepoCat,
  RepoEditResult,
  RepoEntry,
  RepoInfo,
  RepoLockResult,
  RepoProp,
} from "./types";

/** Every bookmark: manual ones first, then one per repository root of the registered working copies. Hidden ones included. */
export const repoBookmarksList = () => call<RepoBookmark[]>("repo_bookmarks_list");
/** Checks the address with `svn info`; a repository that has a bookmark already comes back with `existed: true` (shown again when hidden). */
export const repoBookmarkAdd = (url: string, name?: string | null, credentials?: Credentials) =>
  call<RepoBookmarkAdded>("repo_bookmark_add", { url, name: name ?? null, credentials: credentials ?? null });
export const repoBookmarkRename = (id: string, name: string) => call<void>("repo_bookmark_rename", { id, name });
/** Checks the new address with `svn info`, then saves it: only the bookmark changes. */
export const repoBookmarkSetUrl = (id: string, url: string, credentials?: Credentials) =>
  call<RepoBookmark>("repo_bookmark_set_url", { id, url, credentials: credentials ?? null });
/** Manual bookmarks only (one taken from a working copy is hidden instead). */
export const repoBookmarkRemove = (id: string) => call<void>("repo_bookmark_remove", { id });
export const repoBookmarkHide = (id: string) => call<void>("repo_bookmark_hide", { id });
export const repoBookmarkUnhide = (id: string) => call<void>("repo_bookmark_unhide", { id });

/** One level of a URL at a revision (HEAD without one), with each item's repository lock. */
export const repoListAt = (url: string, rev?: number | null, credentials?: Credentials) =>
  call<RepoEntry[]>("repo_list", { url, rev: rev ?? null, credentials: credentials ?? null });
export const repoInfo = (url: string, rev?: number | null, credentials?: Credentials) =>
  call<RepoInfo>("repo_info", { url, rev: rev ?? null, credentials: credentials ?? null });
/** `svn cat`, at most `maxBytes` (a longer file comes back `truncated`). */
export const repoCat = (url: string, rev: number | null, maxBytes: number, credentials?: Credentials) =>
  call<RepoCat>("repo_cat", { url, rev: rev ?? null, maxBytes, credentials: credentials ?? null });
export const repoProps = (url: string, rev?: number | null, credentials?: Credentials) =>
  call<RepoProp[]>("repo_props", { url, rev: rev ?? null, credentials: credentials ?? null });
/** History of a URL (as it is at `rev`), newest first; `before` is the last revision of the previous page. */
export const repoLog = (url: string, opts: { rev?: number | null; limit?: number; before?: number | null; credentials?: Credentials } = {}) =>
  call<SvnLogEntry[]>("repo_log", {
    url,
    rev: opts.rev ?? null,
    limit: opts.limit ?? 20,
    before: opts.before ?? null,
    credentials: opts.credentials ?? null,
  });
export const repoBlame = (url: string, rev?: number | null, credentials?: Credentials) =>
  call<BlameLine[]>("repo_blame", { url, rev: rev ?? null, credentials: credentials ?? null });

/**
 * Changes on the server: each is one commit with `message`. They reject with "target_exists" (the name is taken),
 * "not_found" (a path is gone), "out_of_date", "authz_denied", "hook_rejected" (`hook_output`), "invalid_name".
 */
export const repoMkdir = (url: string, message: string, parents = false, credentials?: Credentials) =>
  call<RepoEditResult>("repo_mkdir", { url, message, parents, credentials: credentials ?? null });
/** Rename (`intoDir` false: one source, `dest` is its new address) or move into the directory `dest`. History comes along. */
export const repoMove = (sources: string[], dest: string, message: string, intoDir = false, credentials?: Credentials) =>
  call<RepoEditResult>("repo_move", { sources, dest, intoDir, message, credentials: credentials ?? null });
export const repoDelete = (urls: string[], message: string, credentials?: Credentials) =>
  call<RepoEditResult>("repo_delete", { urls, message, credentials: credentials ?? null });
/** Copy at `rev` (HEAD without one). `kind` "branch" / "tag" apply the stricter name rules of the branch dialog. */
export const repoCopy = (p: {
  sources: string[];
  dest: string;
  message: string;
  rev?: number | null;
  intoDir?: boolean;
  kind?: "copy" | "branch" | "tag";
  parents?: boolean;
  credentials?: Credentials;
}) =>
  call<RepoEditResult>("repo_copy", {
    sources: p.sources,
    dest: p.dest,
    message: p.message,
    rev: p.rev ?? null,
    intoDir: p.intoDir ?? false,
    kind: p.kind ?? "copy",
    parents: p.parents ?? false,
    credentials: p.credentials ?? null,
  });
/** Bring back `url` as it was before the revision that deleted it (`rev`): a new revision, the deletion stays in the history. */
export const repoRestoreDeleted = (url: string, rev: number, message?: string | null, credentials?: Credentials) =>
  call<RepoEditResult>("repo_restore_deleted", { url, rev, message: message ?? null, credentials: credentials ?? null });
/** Lock a file on the server. Rejects with "locked_by_other" (`owner`, `comment`) unless `steal`. */
export const repoLock = (url: string, comment: string, steal = false, credentials?: Credentials) =>
  call<RepoLockResult>("repo_lock", { url, comment, steal, credentials: credentials ?? null });
export const repoUnlock = (url: string, force = false, credentials?: Credentials) =>
  call<RepoLockResult>("repo_unlock", { url, force, credentials: credentials ?? null });

/** `svnCheckout` with a depth (and a revision). Cancel with svnCancel("checkout"). */
export const svnCheckoutAt = (
  url: string,
  dest: string,
  opts: { revision?: number | null; depth?: CheckoutDepth; credentials?: Credentials } = {},
) =>
  call<{ revision: number }>("svn_checkout", {
    url,
    dest,
    revision: opts.revision ?? null,
    depth: opts.depth ?? null,
    credentials: opts.credentials ?? null,
  });
/**
 * Exclude a directory from the working copy ("exclude"; rejects with "has_local_changes" and `items` while it has local
 * changes) or get it back with a depth. `target` is relative to the working copy root. Cancel with svnCancel("set_depth").
 */
export const svnSetDepth = (path: string, target: string, depth: CheckoutDepth | "exclude", credentials?: Credentials) =>
  call<DepthResult>("svn_set_depth", { path, target, depth, credentials: credentials ?? null });

/** What `svn import` of the folder will take and skip (svn's global-ignores; read-only). */
export const svnImportPreview = (local: string, url?: string | null, noIgnore = false) =>
  call<ImportPreview>("svn_import_preview", { local, url: url ?? null, noIgnore });
/** Import a folder (or file) into the repository in one commit; progress as "svn-progress" with op "import", cancel with svnCancel("import"). */
export const svnImport = (local: string, url: string, message: string, noIgnore = false, credentials?: Credentials) =>
  call<ImportResult>("svn_import", { local, url, message, noIgnore, credentials: credentials ?? null });
/**
 * Export a clean copy of a URL (at `rev`) or of a working copy path. `dest` must not exist or be an empty directory;
 * rejects with "dest_not_empty" / "target_exists". Progress as "svn-progress" with op "export"; cancel with svnCancel("export")
 * (what was written is removed).
 */
export const svnExport = (urlOrPath: string, dest: string, opts: { rev?: number | null; ignoreExternals?: boolean; credentials?: Credentials } = {}) =>
  call<ExportResult>("svn_export", {
    urlOrPath,
    rev: opts.rev ?? null,
    dest,
    ignoreExternals: opts.ignoreExternals ?? false,
    credentials: opts.credentials ?? null,
  });
/** `svn copy` inside a working copy; a taken name gets " 2" (" 3", ...). Undo with `svnFileOpUndo(path, snapshot_id)` (reverts and removes the copy). */
export const svnCopyInWc = (path: string, from: string, to: string) => call<CopyInWcResult>("svn_copy_in_wc", { path, from, to });


// ---- access and history (2.4.0) ----
import type {
  BugtraqManualRule,
  BugtraqMatch,
  BugtraqRule,
  BugtraqRules,
  CertDetails,
  ClientCertEntry,
  HistoryCacheProgress,
  HistoryCacheStatus,
  HistoryField,
  HistoryRange,
  HistorySearchBatch,
  HistorySearchResult,
  SshInfo,
  SshTestResult,
  SshTrustResult,
  UpgradeResult,
  WcFormat,
} from "./types";

/** The working copy's format, read from disk without running svn (cheap for every workspace). `state` is ok, too_old or too_new. */
export const wcFormatCheck = (path: string) => call<WcFormat>("wc_format_check", { path });
/** `svn upgrade`; progress as "svn-progress" with op "upgrade". No cancel, no undo. A failure with `needs_old_svn_cleanup` needs the old svn's cleanup first. */
export const svnUpgrade = (path: string) => call<UpgradeResult>("svn_upgrade", { path });

/** The saved client certificates. */
export const clientCertList = () => call<ClientCertEntry[]>("client_cert_list");
/**
 * Save the certificate for a server after opening it locally. Rejects with "cert_bad_passphrase", "cert_no_key" or "invalid_value".
 * `remember` keeps the passphrase in the system keychain; without it the passphrase is kept for this run only (`clientCertUnlock` after a restart).
 */
export const clientCertSet = (server: string, file: string, passphrase = "", remember = true) =>
  call<ClientCertEntry>("client_cert_set", { server, file, passphrase, remember });
/** Forget the certificate of a server and its passphrase (the file is left alone). */
export const clientCertRemove = (server: string) => call<void>("client_cert_remove", { server });
/** Open a .p12 / .pfx locally and describe it; nothing is saved. */
export const clientCertInspect = (file: string, passphrase = "") => call<CertDetails>("client_cert_inspect", { file, passphrase });
/** Give the passphrase of a certificate that is not remembered, for this run. */
export const clientCertUnlock = (server: string, passphrase: string) => call<ClientCertEntry>("client_cert_unlock", { server, passphrase });
/** Certificates that end within 14 days and were not reminded about today; each is returned once a day. */
export const clientCertReminders = () => call<ClientCertEntry[]>("client_cert_reminders");

/** Connect once the way svn would (`ssh host svnserve -t`). Rejects with ssh_host_unknown / ssh_host_changed / ssh_no_key / ssh_key_locked / ssh_auth_failed / ssh_unreachable. */
export const sshTest = (url: string) => call<SshTestResult>("ssh_test", { url });
/** Write the host key to known_hosts, only when the host is unknown and its key has this fingerprint. A changed host is refused with ssh_host_changed. */
export const sshTrustHost = (host: string, fingerprint: string, port?: number | null) =>
  call<SshTrustResult>("ssh_trust_host", { host, fingerprint, port: port ?? null });
/** The ssh program in use, the keys found on this computer and whether ssh-agent holds any. Change the program with `settingsSet({ ssh_program })`. */
export const sshInfo = () => call<SshInfo>("ssh_info");

/** The history cache of the working copy's repository. */
export const historyCacheStatus = (path: string) => call<HistoryCacheStatus>("history_cache_status", { path });
/** Every cache on this computer. */
export const historyCacheList = () => call<HistoryCacheStatus[]>("history_cache_list");
/** First fill, resume and update are the same call: it fetches the missing revisions in batches of 500. Progress as "history-cache-progress"; stop with svnCancel("history_cache") (what is stored stays). */
export const historyCacheBuild = (path: string, credentials?: Credentials) =>
  call<HistoryCacheStatus>("history_cache_build", { path, credentials: credentials ?? null });
export const historyCacheUpdate = (path: string, credentials?: Credentials) =>
  call<HistoryCacheStatus>("history_cache_update", { path, credentials: credentials ?? null });
/** Delete the cache and fill it again. */
export const historyCacheRebuild = (path: string, credentials?: Credentials) =>
  call<HistoryCacheStatus>("history_cache_rebuild", { path, credentials: credentials ?? null });
/** Clear the cache of the working copy's repository (`path`) or of a repository UUID; with neither, all of them. Returns how many were removed. */
export const historyCacheClear = (target: { path?: string; uuid?: string } = {}) =>
  call<number>("history_cache_clear", { path: target.path ?? null, uuid: target.uuid ?? null });
/**
 * Search the history: in the cache when a complete one exists, else on the server (newest first; hits stream as
 * "history-search-batch" events carrying `searchId`; stop with svnCancel("history_search")).
 * `scope` "path" (default) limits it to the working copy's folder, "repo" searches the whole repository.
 */
export const historySearch = (
  path: string,
  query: string,
  opts: {
    fields?: HistoryField[];
    range?: HistoryRange;
    limit?: number;
    offset?: number;
    scope?: "path" | "repo";
    searchId?: string;
    credentials?: Credentials;
  } = {},
) =>
  call<HistorySearchResult>("history_search", {
    path,
    query,
    fields: opts.fields ?? [],
    range: opts.range ?? {},
    limit: opts.limit ?? 50,
    offset: opts.offset ?? 0,
    scope: opts.scope ?? null,
    searchId: opts.searchId ?? null,
    credentials: opts.credentials ?? null,
  });
export const onHistoryCacheProgress = (cb: (p: HistoryCacheProgress) => void): Promise<UnlistenFn> => listen<HistoryCacheProgress>("history-cache-progress", cb);
export const onHistorySearchBatch = (cb: (b: HistorySearchBatch) => void): Promise<UnlistenFn> => listen<HistorySearchBatch>("history-search-batch", cb);

/** The issue rule of a working copy: the repository's `bugtraq:*` properties (nearest folder up to the root), else the one typed in here. */
export const bugtraqRules = (path: string) => call<BugtraqRules>("bugtraq_rules", { path });
/** Save a rule typed in for this working copy. Rejects with "invalid_value" for a regex that does not compile or an address without %BUGID%. */
/** Rules often come out of a store (Vue proxies); the bridge cannot copy those, so send plain data. */
const plain = <T>(v: T): T => JSON.parse(JSON.stringify(v ?? null)) as T;
export const bugtraqManualSet = (path: string, rule: BugtraqManualRule) => call<BugtraqRules>("bugtraq_manual_set", { path, rule: plain(rule) });
export const bugtraqManualRemove = (path: string) => call<void>("bugtraq_manual_remove", { path });
/** The issue numbers in a text; positions are UTF-16 code units. Rejects with "invalid_value" for a regex that does not compile. */
export const bugtraqMatch = (text: string, rules: BugtraqRule) => call<BugtraqMatch[]>("bugtraq_match", { text, rules: plain(rules) });
/** Check a rule (or a manual one) without saving it; resolves to the rule it stands for. */
export const bugtraqValidate = (rule: { rules?: BugtraqRule; manual?: BugtraqManualRule }) =>
  call<BugtraqRule>("bugtraq_validate", { rules: plain(rule.rules ?? null), manual: plain(rule.manual ?? null) });

// ---- images, timeline, command log, terminal, quick look (2.5.0) ----

/** Both sides of an image (the picture, base64, shrunk when very large; size; what the header says it is). `path` / `target` can be left out when both sides are addresses. */
export const imageVersions = (
  opts: { path?: string; target?: string; left: ImageSource; right: ImageSource; credentials?: Credentials },
) =>
  call<ImageVersions>("image_versions", {
    path: opts.path ?? null,
    target: opts.target ?? null,
    left: opts.left,
    right: opts.right,
    credentials: opts.credentials ?? null,
  });

/** The history of files / folders as lanes of points (renames and copies followed). A target is a path in the working copy, an address, or an object that continues a lane. 200 commits per lane by default. */
export const timeline = (
  path: string | null,
  targets: (string | TimelineTarget)[],
  opts: { limit?: number; beforeRev?: number; credentials?: Credentials } = {},
) =>
  call<{ lanes: TimelineLane[] }>("timeline", {
    path,
    targets,
    limit: opts.limit ?? null,
    beforeRev: opts.beforeRev ?? null,
    credentials: opts.credentials ?? null,
  });

export const cmdlogList = (filter: CmdLogFilter = {}, offset = 0, limit = 100) => call<CmdLogPage>("cmdlog_list", { filter, offset, limit });
export const cmdlogGet = (id: number) => call<CmdLogEntry>("cmdlog_get", { id });
/** Empty text removes the note. A record with a note is never cleaned up. */
export const cmdlogNote = (id: number, text: string) => call<void>("cmdlog_note", { id, text });
/** The records matching the filter as masked text or JSON, oldest first. */
export const cmdlogExport = (filter: CmdLogFilter = {}, format: "text" | "json" = "text") => call<string>("cmdlog_export", { filter, format });
/** Delete every record, the ones with a note too; resolves to how many. */
export const cmdlogClear = () => call<number>("cmdlog_clear");
export const cmdlogStats = () => call<CmdLogStats>("cmdlog_stats");

export const terminalList = () => call<TerminalList>("terminal_list");
/** Open a folder (or the folder of a file) in the terminal of the settings. Rejects with "tool_not_found" (and `candidates`) when it is not installed. */
export const openTerminal = (dir: string) => call<TerminalOpened>("open_terminal", { dir });

/** macOS: show files in the system Quick Look panel (full paths). */
export const quickLook = (paths: string[]) => call<{ count: number }>("quick_look", { paths });
/** Export one repository file to a temporary folder for quick look; `svn-progress` events (op "quick_look") report it. */
export const quickLookExport = (url: string, rev?: number, credentials?: Credentials) =>
  call<QuickLookExported>("quick_look_export", { url, rev: rev ?? null, credentials: credentials ?? null });
/** What to show for a file in the in-app preview (Windows): text start, image, PDF or nothing. */
export const previewFile = (path: string, maxBytes?: number) => call<FilePreview>("preview_file", { path, maxBytes: maxBytes ?? null });

// ---- update preflight (2.5.0) ----
/** Files with local changes the server changed too, with the server commits behind them. Network. */
export const updatePreflight = (path: string, credentials?: Credentials) =>
  call<Preflight>("update_preflight", { path, credentials: credentials ?? null });
/** `local`: the user's change; `server`: the server's change from the file's revision up to `revision` (newest when omitted). */
export const updatePreflightDiff = (
  path: string,
  target: string,
  side: "local" | "server",
  revision?: number | null,
  credentials?: Credentials,
) => call<DiffFile>("update_preflight_diff", { path, target, side, revision: revision ?? null, credentials: credentials ?? null });
/** Update everything to `revision` with a choice per file; files not listed are updated as usual. Progress as svnUpdate (op "update"), cancel with svnCancel("update"). */
export const svnUpdateWithChoices = (
  path: string,
  revision: number,
  choices: Record<string, PreflightChoice>,
  credentials?: Credentials,
  skipSnapshot = false,
) => call<UpdateChoicesResult>("svn_update_with_choices", { path, revision, choices, credentials: credentials ?? null, skipSnapshot });
/** Files whose local version was kept by an update with choices and not yet committed or reverted (relative paths). */
export const keptLocalList = (path: string) => call<string[]>("kept_local_list", { path });
