/// <reference types="vite/client" />
declare module "*.vue" {
  import type { DefineComponent } from "vue";
  const component: DefineComponent<object, object, unknown>;
  export default component;
}

interface Window {
  /** Demo only: what the "choose a dump file" dialog answers. */
  __dumpPick?: string;
  /** Demo only: every path handed to `openPath`. */
  __opened?: string[];
  __sshCalls?: string[];
  /** Exposed by electron/preload.ts; in demo mode installed by src/mock. */
  opensvn?: {
    /** Resolves to `{ ok }` or `{ err }` (a CommandError); never rejects for backend errors. */
    invoke(method: string, params?: Record<string, unknown>): Promise<{ ok: unknown } | { err: unknown }>;
    on(event: string, cb: (payload: unknown) => void): () => void;
    /** The language setting (electron/lang.ts); in demo mode installed by src/mock. */
    lang?: import("./api/langTypes").LangBridge;
    /** The app's own version (package.json), not the backend's. */
    appVersion(): Promise<string>;
    /** Show a file or folder in Finder / Explorer. */
    revealInFolder(target: string): Promise<void>;
    setSidebarRail?(rail: boolean): void;
    closeAnswer?(proceed: boolean): void;
    closeTasks?(): import("./utils/quitTasks").QuitTask[];
    /** A well-known folder: home, desktop, documents, downloads, or `open` (the temp folder files go to before they are opened). */
    appPath(name: "home" | "desktop" | "documents" | "downloads" | "open"): Promise<string>;
    /** Open a file OpenSvn exported to the `open` folder with the system's default application; "" = opened, null = cancelled, otherwise why not. */
    openPath(target: string): Promise<string | null>;
    /** Save dialog; writes `text` to the chosen file and resolves to its path, or null when cancelled. */
    saveTextFile(opts: { text: string; defaultName?: string; title?: string }): Promise<string | null>;
    /** Save dialog that only returns the picked path (null when cancelled); writes nothing. */
    savePath?(opts: { defaultPath?: string; title?: string }): Promise<string | null>;
    /** The path of a file dropped into the window. */
    pathForFile?(file: File): string;
    /** Update reminder and self-update (electron/updater.ts). */
    update?: import("./api/updateTypes").UpdateBridge;
    /** New-commit notifications (electron/notify.ts). */
    notify?: import("./api/notifyTypes").NotifyBridge;
    openDialog(opts: {
      directory?: boolean;
      multiple?: boolean;
      title?: string;
      defaultPath?: string;
      filters?: { name: string; extensions: string[] }[];
    }): Promise<string | string[] | null>;
  };
}
