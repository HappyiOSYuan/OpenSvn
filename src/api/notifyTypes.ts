// Types shared by the new-commit notifications in the main process (electron/notify.ts) and the page.

export interface NotifyPrefs {
  /** The master switch: off means no timer and no requests to any server. */
  enabled: boolean;
  /** Only tell when a new commit touches a file that is also changed here. */
  only_overlap: boolean;
  /** Working copies (paths) the user unticked; every other one is checked. */
  off: string[];
}

/** New commits of other people in one repository address. */
export interface IncomingItem {
  /** The repository address: one card / notification each. */
  key: string;
  /** The working copy that would get them. */
  path: string;
  name: string;
  count: number;
  /** The newest of them. */
  author: string;
  revision: number;
  date: string;
  message: string;
  /** Files changed here that these commits change too (relative paths). */
  overlap: string[];
  /** The newest commit that touches one of them. */
  overlapBy: { author: string; revision: number; message: string } | null;
}

export interface NotifySnapshot {
  prefs: NotifyPrefs;
  /** The system can show notifications at all. */
  supported: boolean;
  /** What the system said when the last notification could not be shown, "" otherwise. */
  lastError: string;
  platform: "mac" | "win";
}

/** A click on a system notification. */
export interface NotifyOpen {
  path: string;
  revision: number;
}

export interface NotifyBridge {
  getState(): Promise<NotifySnapshot>;
  setPrefs(patch: Partial<NotifyPrefs>): Promise<NotifyPrefs>;
  test(): Promise<void>;
  openSettings(): Promise<void>;
  /** The click that opened this window, if one did. */
  takeOpen(): Promise<NotifyOpen | null>;
  onState(cb: (snapshot: NotifySnapshot) => void): () => void;
  onItems(cb: (items: IncomingItem[]) => void): () => void;
  onOpen(cb: (open: NotifyOpen) => void): () => void;
}

export const DEFAULT_NOTIFY_PREFS: NotifyPrefs = { enabled: false, only_overlap: false, off: [] };
