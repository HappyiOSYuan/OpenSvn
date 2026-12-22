// New-commit notifications (main process): the timer, the backend calls, the files and the system
// notifications. The rules are in notifyLogic.ts. Nothing is asked of any server while the switch is off,
// and nothing here ever asks for a login: a failure is silent and retried later.
import { app, BrowserWindow, ipcMain, Notification, powerMonitor, shell } from "electron";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { t } from "../src/i18n/core.ts";
import { DEFAULT_NOTIFY_PREFS, type IncomingItem, type NotifyOpen, type NotifyPrefs, type NotifySnapshot } from "../src/api/notifyTypes";
import type { Core, CoreReply } from "./core";
import { addOwn, addUp, editedUrl, inRepo, madeRevision, mergeNotifyPrefs, parseState, runRound, systemNotes, POLL_MS, type Backoff, type Commit, type NotifyIo, type NotifyState, type NotifyWc, type SystemNote } from "./notifyLogic";

const FIRST_MS = 30_000;
const WAKE_MS = 10_000;

export interface NotifyHost {
  core: Core;
  /** The window, when there is one. */
  window(): BrowserWindow | null;
  /** Bring the window up (opens one if it was closed). */
  show(): BrowserWindow;
}

/** The method results this module reads. */
async function call<T>(core: Core, method: string, params: Record<string, unknown>): Promise<T> {
  const reply = await core.invoke(method, params);
  if ("err" in reply) throw new Error(reply.err.message);
  return reply.ok as T;
}

/** Count one more user of `key`; call the returned function when done. */
function hold(map: Map<string, number>, key: string): () => void {
  map.set(key, (map.get(key) ?? 0) + 1);
  return () => {
    const n = (map.get(key) ?? 1) - 1;
    if (n > 0) map.set(key, n);
    else map.delete(key);
  };
}

export class Notifier {
  private prefs: NotifyPrefs = { ...DEFAULT_NOTIFY_PREFS };
  private state: NotifyState = parseState(null);
  private readonly backoff = new Map<string, Backoff>();
  private readonly prefsFile = path.join(app.getPath("userData"), "notify-prefs.json");
  private readonly stateFile = path.join(app.getPath("userData"), "notify-state.json");
  private timer: ReturnType<typeof setTimeout> | null = null;
  private running = false;
  private again = false;
  private lastError = "";
  private pendingOpen: NotifyOpen | null = null;
  private readonly busyPaths = new Map<string, number>();
  private readonly editedUrls = new Map<string, number>();
  private readonly shown = new Map<string, Notification>();
  /** Told by system notification and not looked at yet. */
  private readonly unseen = new Map<string, IncomingItem>();

  constructor(private readonly host: NotifyHost) {
    this.prefs = mergeNotifyPrefs(DEFAULT_NOTIFY_PREFS, this.read(this.prefsFile));
    this.state = parseState(this.read(this.stateFile));
  }

  private read(file: string): unknown {
    try {
      return JSON.parse(readFileSync(file, "utf8"));
    } catch {
      return null;
    }
  }

  private write(file: string, value: unknown): void {
    try {
      writeFileSync(file, JSON.stringify(value, null, 2));
    } catch {
      /* it just does not persist */
    }
  }

  start(): void {
    if (this.prefs.enabled) this.schedule(FIRST_MS);
    powerMonitor.on("resume", () => {
      if (this.prefs.enabled) this.schedule(WAKE_MS, true);
    });
    app.on("browser-window-focus", () => this.unseen.clear());
  }

  private schedule(ms: number, force = false): void {
    if (this.timer) clearTimeout(this.timer);
    this.timer = setTimeout(() => void this.round(force), ms);
    this.timer.unref();
  }

  private async round(force = false): Promise<void> {
    if (this.running) {
      this.again = true;
      return;
    }
    this.running = true;
    try {
      const items = this.prefs.enabled ? await this.poll(force) : [];
      this.deliver(items.filter((i) => this.prefs.enabled && !this.prefs.off.includes(i.path)));
    } catch {
      /* the next round tries again */
    } finally {
      // Switched off while this round ran: what it noted no longer counts.
      if (!this.prefs.enabled) this.state.marks = {};
      this.write(this.stateFile, this.state);
      this.running = false;
      if (this.prefs.enabled) this.schedule(this.again ? 0 : POLL_MS);
      this.again = false;
    }
  }

  private async poll(force: boolean): Promise<IncomingItem[]> {
    const core = this.host.core;
    const list = await call<NotifyWc[]>(core, "workspace_list", {});
    const io: NotifyIo = {
      info: async (p) => {
        try {
          const i = await call<{ url: string; repository_root: string; revision: number }>(core, "svn_info", { path: p });
          return { url: i.url, root: i.repository_root, revision: i.revision };
        } catch {
          return null;
        }
      },
      incoming: (p) => call<Commit[]>(core, "svn_incoming_log", { path: p, target: null, credentials: null }),
      changed: async (p) => {
        const items = await call<{ path: string; status: string; prop_status: string }[]>(core, "svn_status", { path: p });
        return items.filter((s) => s.status !== "unversioned" && s.status !== "ignored").map((s) => s.path);
      },
      accounts: () => call<{ server: string; username: string }[]>(core, "svn_auth_list", {}),
      busy: (p) => this.busyPaths.has(p),
      editing: (root) => [...this.editedUrls.keys()].some((url) => inRepo(url, root)),
      now: () => Date.now(),
    };
    return runRound(list, this.prefs, this.state, this.backoff, io, { force });
  }

  /**
   * Runs a backend call, keeping polls away from what it writes and noting the revision it makes,
   * so that this app's own commits are not told as news.
   */
  async track(method: string, params: object, writes: boolean, run: () => Promise<CoreReply>): Promise<CoreReply> {
    const url = editedUrl(method, params);
    const wc = (params as { path?: unknown }).path;
    const releaseWc = typeof wc === "string" && (writes || url) ? hold(this.busyPaths, wc) : null;
    const releaseUrl = url ? hold(this.editedUrls, url) : null;
    try {
      const reply = await run();
      const revision = "ok" in reply ? madeRevision(method, reply.ok) : null;
      // Noted before the copy or repository counts as free again.
      if (revision !== null) await this.note(url, typeof wc === "string" ? wc : null, revision);
      return reply;
    } finally {
      releaseWc?.();
      releaseUrl?.();
    }
  }

  private async note(url: string | null, wc: string | null, revision: number): Promise<void> {
    try {
      // A repository operation names its URL; a commit names the working copy.
      const key = url ?? (wc ? (await call<{ repository_root: string }>(this.host.core, "svn_info", { path: wc })).repository_root : null);
      if (!key) return;
      addOwn(this.state, key, revision);
      this.write(this.stateFile, this.state);
    } catch {
      /* the account name may still tell */
    }
  }

  private deliver(items: IncomingItem[]): void {
    if (!items.length) return;
    const win = this.host.window();
    if (win && win.isVisible() && !win.isMinimized() && win.isFocused()) {
      win.webContents.send("notify:items", items);
      return;
    }
    if (!Notification.isSupported()) return;
    const merged = items.map((i) => {
      const next = addUp(this.unseen.get(i.key), i);
      this.unseen.set(i.key, next);
      return next;
    });
    for (const note of systemNotes(merged)) this.notify(note);
  }

  private notify(note: SystemNote): void {
    this.shown.get(note.tag)?.close();
    const n = new Notification({ title: note.title, body: note.body });
    n.on("click", () => this.open({ path: note.path, revision: note.revision }));
    n.on("show", () => this.setError(""));
    n.on("failed", (_e, error) => this.setError(String(error)));
    this.shown.set(note.tag, n);
    n.show();
  }

  private open(target: NotifyOpen): void {
    this.unseen.clear();
    const had = this.host.window();
    const win = this.host.show();
    if (had && !win.webContents.isLoading()) win.webContents.send("notify:open", target);
    else this.pendingOpen = target;
  }

  private setError(error: string): void {
    if (this.lastError === error) return;
    this.lastError = error;
    this.push();
  }

  snapshot(): NotifySnapshot {
    return { prefs: this.prefs, supported: Notification.isSupported(), lastError: this.lastError, platform: process.platform === "darwin" ? "mac" : "win" };
  }

  private push(): void {
    for (const win of BrowserWindow.getAllWindows()) if (!win.isDestroyed()) win.webContents.send("notify:state", this.snapshot());
  }

  setPrefs(patch: unknown): NotifyPrefs {
    const before = this.prefs;
    const next = mergeNotifyPrefs(before, patch);
    this.prefs = next;
    this.write(this.prefsFile, next);
    this.push();
    if (!next.enabled) {
      if (this.timer) clearTimeout(this.timer);
      this.timer = null;
      this.backoff.clear();
      this.unseen.clear();
      this.state.marks = {};
      this.write(this.stateFile, this.state);
      return next;
    }
    for (const p of next.off) delete this.state.marks[p];
    // Newly watched: note where the server is now, so that what is there already is never told.
    if (!before.enabled || before.off.some((p) => !next.off.includes(p))) this.schedule(0);
    return next;
  }

  registerIpc(): void {
    ipcMain.handle("notify:get-state", () => this.snapshot());
    ipcMain.handle("notify:set-prefs", (_e, patch: unknown) => this.setPrefs(patch));
    ipcMain.handle("notify:test", () => {
      if (Notification.isSupported()) this.notify({ tag: "test", title: "OpenSvn", body: t("这是一条测试通知"), path: "", revision: 0 });
    });
    ipcMain.handle("notify:open-settings", () => shell.openExternal(process.platform === "darwin" ? "x-apple.systempreferences:com.apple.Notifications-Settings.extension" : "ms-settings:notifications"));
    ipcMain.handle("notify:take-open", () => {
      const open = this.pendingOpen;
      this.pendingOpen = null;
      return open;
    });
  }
}
