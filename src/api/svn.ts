import { invoke, listen, type UnlistenFn } from "./bridge";
import type {
  AppInfo,
  AppSettings,
  BlameLine,
  BlockChoice,
  CommandError,
  CommitResult,
  ConflictDetail,
  Credentials,
  DiffFile,
  DiffStat,
  IncomingCount,
  InstallLogLine,
  PrecommitReport,
  ResolveAccept,
  ResolveResult,
  RevisionFile,
  SavedAccount,
  SvnDetection,
  SvnInfo,
  SvnLogEntry,
  SvnProgress,
  SvnStatus,
  TreeChoice,
  TreeResolveResult,
  UpdateResult,
  WorkspaceEntry,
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

// ---- working copy ----
export const svnStatus = (path: string) => call<SvnStatus[]>("svn_status", { path });
export const svnInfo = (path: string) => call<SvnInfo>("svn_info", { path });
export const svnDiff = (path: string, file: string, revision?: number | null, force = false) =>
  call<DiffFile>("svn_diff", { path, file, revision: revision ?? null, force });
export const svnDiffStats = (path: string) => call<DiffStat[]>("svn_diff_stats", { path });
export const svnRevert = (path: string, files: string[]) => call<void>("svn_revert", { path, files });
export const svnAdd = (path: string, files: string[]) => call<void>("svn_add", { path, files });
/** Local rule check of the files about to be committed. Cancel it with svnCancel("precommit"). */
export const svnPrecommitCheck = (path: string, files: string[]) =>
  call<PrecommitReport>("svn_precommit_check", { path, files });
export const svnCleanup = (path: string) => call<void>("svn_cleanup", { path });
export const svnDeleteUnversioned = (path: string, files: string[]) =>
  call<void>("svn_delete_unversioned", { path, files });

// ---- conflicts ----
export const svnConflictDetail = (path: string, file: string) =>
  call<ConflictDetail>("svn_conflict_detail", { path, file });
/** Every block needs a choice. Rejects with kind "other" when the file changed since svnConflictDetail. */
export const svnResolveBlocks = (path: string, file: string, fingerprint: string, choices: BlockChoice[]) =>
  call<void>("svn_resolve_blocks", { path, file, fingerprint, choices });
/** With `theirs-full` or `base` a copy of the local version is moved to the system trash first. */
export const svnResolve = (path: string, files: string[], accept: ResolveAccept) =>
  call<ResolveResult>("svn_resolve", { path, files, accept });
/** `svn propset` (multi-line value kept) then `resolve --accept working`. */
export const svnResolveProp = (path: string, target: string, name: string, value: string) =>
  call<void>("svn_resolve_prop", { path, target, name, value });
export const svnResolveTree = (path: string, file: string, choice: TreeChoice) =>
  call<TreeResolveResult>("svn_resolve_tree", { path, file, choice });
export const svnMessageHistory = () => call<string[]>("svn_message_history");

// ---- network commands (all accept optional credentials) ----
export const svnUpdate = (path: string, credentials?: Credentials) =>
  call<UpdateResult>("svn_update", { path, credentials: credentials ?? null });
export const svnIncomingCount = (path: string, credentials?: Credentials) =>
  call<IncomingCount>("svn_incoming_count", { path, credentials: credentials ?? null });
export const svnCommit = (path: string, files: string[], message: string, credentials?: Credentials) =>
  call<CommitResult>("svn_commit", { path, files, message, credentials: credentials ?? null });

export interface LogQuery {
  limit: number;
  before?: number | null;
  search?: string | null;
  author?: string | null;
  sinceDays?: number | null;
  /** File or directory (relative to the working copy root) whose history is wanted. */
  target?: string | null;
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
    credentials: credentials ?? null,
  });
export const svnIncomingLog = (path: string, target?: string | null, credentials?: Credentials) =>
  call<SvnLogEntry[]>("svn_incoming_log", { path, target: target ?? null, credentials: credentials ?? null });
export const svnRevisionFiles = (path: string, revision: number, credentials?: Credentials) =>
  call<RevisionFile[]>("svn_revision_files", { path, revision, credentials: credentials ?? null });
export const svnBlame = (path: string, file: string, revision?: number | null, credentials?: Credentials) =>
  call<BlameLine[]>("svn_blame", { path, file, revision: revision ?? null, credentials: credentials ?? null });

export const svnCheckout = (
  url: string,
  dest: string,
  revision?: number | null,
  credentials?: Credentials,
) => call<{ revision: number }>("svn_checkout", { url, dest, revision: revision ?? null, credentials: credentials ?? null });
/** Resolves with whether an operation was running. `op` is e.g. "checkout" or "precommit". */
export const svnCancel = (op: string) => call<boolean>("svn_cancel", { op });
export const svnTrustCert = (host: string, fingerprint: string, permanent: boolean) =>
  call<void>("svn_trust_cert", { host, fingerprint, permanent });

export const svnAuthList = () => call<SavedAccount[]>("svn_auth_list");
export const svnAuthRemove = (realm: string, username: string) => call<void>("svn_auth_remove", { realm, username });

// ---- events ----
export const onInstallLog = (cb: (line: InstallLogLine) => void): Promise<UnlistenFn> =>
  listen<InstallLogLine>("svn-install-log", cb);
export const onInstallFinished = (cb: (code: number | null) => void): Promise<UnlistenFn> =>
  listen<{ code: number | null }>("svn-install-finished", (p) => cb(p.code));
export const onSvnProgress = (cb: (p: SvnProgress) => void): Promise<UnlistenFn> =>
  listen<SvnProgress>("svn-progress", cb);
