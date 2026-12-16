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
}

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
export interface DiffFile {
  path: string;
  binary: boolean;
  too_large: number | null;
  added: number;
  removed: number;
  hunks: Hunk[];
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
}
export interface IncomingCount {
  base: number;
  head: number;
  count: number;
}
export interface CommitResult {
  revision: number;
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
