// Preload: the only bridge between the sandboxed page and the main process.
import { contextBridge, ipcRenderer, webUtils } from "electron";
import type { LangState } from "../src/api/langTypes";
import type { IncomingItem, NotifyOpen, NotifyPrefs, NotifySnapshot } from "../src/api/notifyTypes";
import type { UpdatePrefs, UpdateSnapshot } from "../src/api/updateTypes";

/** Subscribe to one message channel of the main process. */
function follow<T>(channel: string, cb: (payload: T) => void): () => void {
  const listener = (_e: Electron.IpcRendererEvent, payload: T) => cb(payload);
  ipcRenderer.on(channel, listener);
  return () => {
    ipcRenderer.removeListener(channel, listener);
  };
}

/** Backend events the page may subscribe to. */
const EVENTS = new Set(["svn-progress", "svn-transfer", "svn-install-log", "svn-install-finished", "wc-status-delta", "server-backup", "history-cache-progress", "history-search-batch", "verify-progress", "schedule-progress", "dump-progress"]);

contextBridge.exposeInMainWorld("opensvn", {
  invoke: (method: string, params?: Record<string, unknown>) => ipcRenderer.invoke("core:invoke", method, params ?? {}),
  on: (event: string, cb: (payload: unknown) => void) => {
    if (!EVENTS.has(event)) throw new Error(`unknown event ${event}`);
    const channel = `core:event:${event}`;
    const listener = (_e: Electron.IpcRendererEvent, payload: unknown) => cb(payload);
    ipcRenderer.on(channel, listener);
    return () => {
      ipcRenderer.removeListener(channel, listener);
    };
  },
  lang: {
    // Asked synchronously, so that the first frame is in the right language.
    initial: ipcRenderer.sendSync("lang:get") as LangState,
    set: (setting: string) => ipcRenderer.invoke("lang:set", setting),
    onState: (cb: (state: LangState) => void) => follow("lang:state", cb),
  },
  appVersion: (): Promise<string> => ipcRenderer.invoke("app:version"),
  revealInFolder: (target: string) => ipcRenderer.invoke("shell:reveal", target),
  setSidebarRail: (rail: boolean) => ipcRenderer.send("window:sidebar-rail", rail),
  /** The answer to "unsaved changes" after the window refused to close. */
  closeAnswer: (proceed: boolean) => ipcRenderer.send("window:close-answer", proceed),
  /** Asked while the window is closing: the long tasks this close would cancel (none when the app stays). */
  closeTasks: () => ipcRenderer.sendSync("window:close-tasks"),
  appPath: (name: string) => ipcRenderer.invoke("app:path", name),
  openPath: (target: string) => ipcRenderer.invoke("shell:open-path", target),
  saveTextFile: (opts: Record<string, unknown>) => ipcRenderer.invoke("dialog:save-text", opts),
  savePath: (opts: Record<string, unknown>) => ipcRenderer.invoke("dialog:save-path", opts),
  openDialog: (opts: Record<string, unknown>) => ipcRenderer.invoke("dialog:open", opts),
  /** The path of a file dropped into the window (the File object has no path any more). */
  pathForFile: (file: File): string => webUtils.getPathForFile(file),
  notify: {
    getState: () => ipcRenderer.invoke("notify:get-state"),
    setPrefs: (patch: Partial<NotifyPrefs>) => ipcRenderer.invoke("notify:set-prefs", patch),
    test: () => ipcRenderer.invoke("notify:test"),
    openSettings: () => ipcRenderer.invoke("notify:open-settings"),
    takeOpen: () => ipcRenderer.invoke("notify:take-open"),
    onState: (cb: (snapshot: NotifySnapshot) => void) => follow("notify:state", cb),
    onItems: (cb: (items: IncomingItem[]) => void) => follow("notify:items", cb),
    onOpen: (cb: (open: NotifyOpen) => void) => follow("notify:open", cb),
  },
  update: {
    getState: () => ipcRenderer.invoke("update:get-state"),
    check: () => ipcRenderer.invoke("update:check"),
    download: () => ipcRenderer.invoke("update:download"),
    cancel: () => ipcRenderer.invoke("update:cancel"),
    install: () => ipcRenderer.invoke("update:install"),
    skip: (version: string) => ipcRenderer.invoke("update:skip", version),
    openRelease: () => ipcRenderer.invoke("update:open-release"),
    setPrefs: (patch: Partial<UpdatePrefs>) => ipcRenderer.invoke("update:set-prefs", patch),
    onState: (cb: (snapshot: UpdateSnapshot) => void) => {
      const listener = (_e: Electron.IpcRendererEvent, snapshot: UpdateSnapshot) => cb(snapshot);
      ipcRenderer.on("update:state", listener);
      return () => {
        ipcRenderer.removeListener("update:state", listener);
      };
    },
  },
});
