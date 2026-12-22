// Types shared by the updater in the main process (electron/updater.ts) and the page (src/stores/updater.ts).

export type UpdateErrorKind = "network" | "verify" | "location" | "other";

export type UpdateState =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "available"; version: string; notes: string; date: string; size: number }
  | { kind: "downloading"; version: string; percent: number; bytes: number; total: number; speed: number }
  | { kind: "ready"; version: string }
  | {
      kind: "error";
      errorKind: UpdateErrorKind;
      message: string;
      fallbackUrl: string;
      version?: string;
      /** Why the app cannot replace itself (errorKind "location"): disk image, a folder that cannot be written (mac), install folder needing admin rights (Windows). */
      reason?: "dmg" | "dir" | "admin";
      /** The app (mac) or install folder (Windows) that cannot be replaced. */
      path?: string;
      /** Bytes already downloaded when the download failed. */
      bytes?: number;
      /** Whether the check itself or the download failed. */
      phase?: "check" | "download";
    }
  | { kind: "up-to-date"; checkedAt: number };

export interface UpdatePrefs {
  /** Look for a new version at start and every 6 hours. */
  update_auto_check: boolean;
  /** Download a new version in the background once it is found. */
  update_auto_download: boolean;
  /** Install a downloaded version when the app quits. */
  update_install_on_quit: boolean;
  /** A version the user chose not to be reminded about. */
  update_skipped_version: string;
  /** Pop up a dialog once when a new version is there. */
  update_popup_prompt: boolean;
  /** The last version the dialog was popped up for: it does not pop up for that one again. */
  update_prompted_version: string;
}

/** The release being offered: what the notes panel shows. */
export interface UpdateRelease {
  version: string;
  /** Markdown of the release body. */
  notes: string;
  /** ISO time of publishing, "" when unknown. */
  date: string;
  /** Size of this platform's package in bytes. */
  size: number;
  /** Installer files of the release. */
  assets: { name: string; size: number }[];
}

export interface UpdateSnapshot {
  state: UpdateState;
  prefs: UpdatePrefs;
  /** The running version. */
  current: string;
  /** False in dev and demo mode, where nothing is checked. */
  enabled: boolean;
  /** Message of the last automatic check that failed, "" when it worked. Not an error state: only manual checks and downloads become one. */
  lastCheckError: string;
  /** The release found by the last check, null before any check found one. */
  release: UpdateRelease | null;
  /** When the last check succeeded (ms since epoch), 0 when none has. */
  lastCheckedAt: number;
  /** The system the app runs on (decides the texts about installers). */
  platform: "mac" | "win";
}

/** Result of `update:install`: `busy` means an SVN write is running; try again when it is done. */
export type UpdateInstallResult = { ok: true } | { ok: false; busy?: boolean; message?: string };

export interface UpdateBridge {
  getState(): Promise<UpdateSnapshot>;
  check(): Promise<void>;
  download(): Promise<void>;
  cancel(): Promise<void>;
  install(): Promise<UpdateInstallResult>;
  skip(version: string): Promise<void>;
  /** The fallback for every failure ("下载安装包"): opens the GitHub release page in the browser. */
  openRelease(): Promise<void>;
  setPrefs(patch: Partial<UpdatePrefs>): Promise<UpdatePrefs>;
  onState(cb: (snapshot: UpdateSnapshot) => void): () => void;
}

export const DEFAULT_UPDATE_PREFS: UpdatePrefs = {
  update_auto_check: true,
  update_auto_download: true,
  update_install_on_quit: true,
  update_skipped_version: "",
  update_popup_prompt: true,
  update_prompted_version: "",
};
