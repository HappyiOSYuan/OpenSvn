// Preload: the only bridge between the sandboxed page and the main process.
import { contextBridge, ipcRenderer, webUtils } from "electron";

/** Backend events the page may subscribe to. */
const EVENTS = new Set(["svn-progress", "svn-transfer", "svn-install-log", "svn-install-finished", "wc-status-delta", "server-backup", "history-cache-progress", "history-search-batch"]);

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
  appVersion: (): Promise<string> => ipcRenderer.invoke("app:version"),
  revealInFolder: (target: string) => ipcRenderer.invoke("shell:reveal", target),
  appPath: (name: string) => ipcRenderer.invoke("app:path", name),
  openPath: (target: string) => ipcRenderer.invoke("shell:open-path", target),
  saveTextFile: (opts: Record<string, unknown>) => ipcRenderer.invoke("dialog:save-text", opts),
  openDialog: (opts: Record<string, unknown>) => ipcRenderer.invoke("dialog:open", opts),
  /** The path of a file dropped into the window (the File object has no path any more). */
  pathForFile: (file: File): string => webUtils.getPathForFile(file),
});
