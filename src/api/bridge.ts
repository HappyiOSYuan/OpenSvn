// The only place the frontend talks to the Electron preload bridge (`window.opensvn`).

import { t } from "../i18n";

export type UnlistenFn = () => void;

export interface OpenDialogOptions {
  directory?: boolean;
  multiple?: boolean;
  title?: string;
  defaultPath?: string;
  filters?: { name: string; extensions: string[] }[];
}

function bridge() {
  if (!window.opensvn) throw new Error(t("OpenSvn 桥接层不可用"));
  return window.opensvn;
}

/** Call a backend method; a backend failure rejects with the CommandError object. */
export async function invoke<T>(method: string, params?: Record<string, unknown>): Promise<T> {
  const reply = await bridge().invoke(method, params);
  if ("err" in reply) throw reply.err;
  return reply.ok as T;
}

/** Subscribe to a backend event; resolves to the unsubscribe function. */
export async function listen<T>(event: string, cb: (payload: T) => void): Promise<UnlistenFn> {
  return bridge().on(event, (payload) => cb(payload as T));
}

/** Native open dialog: the picked path, an array when `multiple`, or null when cancelled. */
export function openDialog(opts: OpenDialogOptions): Promise<string | string[] | null> {
  return bridge().openDialog(opts);
}

/** Show a file or folder in Finder / Explorer (selects it in its parent folder). */
export async function revealInFolder(target: string): Promise<void> {
  await bridge().revealInFolder(target);
}

/** Save dialog that writes `text` to the file the user picks; the picked path, or null when cancelled. */
export function saveTextFile(opts: { text: string; defaultName?: string; title?: string }): Promise<string | null> {
  return bridge().saveTextFile(opts);
}

/** Save dialog that writes nothing: the picked path, or null when cancelled. Replacing is confirmed in the dialog. */
export function savePath(opts: { defaultPath?: string; title?: string }): Promise<string | null> {
  return bridge().savePath?.(opts) ?? Promise.resolve(null);
}

/** A well-known folder (`open` is the temp folder files are exported to before they are opened). "" when unknown. */
export async function appPath(name: "home" | "desktop" | "documents" | "downloads" | "open"): Promise<string> {
  try {
    return (await bridge().appPath(name)) || "";
  } catch {
    return "";
  }
}

/** Open a file with the system's default application: "" = opened, null = the user cancelled the question, otherwise why not. */
export async function openPath(target: string): Promise<string | null> {
  return bridge().openPath(target);
}

/** macOS: the window buttons move in while the sidebar is collapsed to its rail. */
export function setSidebarRail(rail: boolean): void {
  window.opensvn?.setSidebarRail?.(rail);
}
