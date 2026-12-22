// The temporary copies "用默认程序打开" exports: kept read-only, removed after a week. No Electron here, so it can be tested.
import { chmodSync, lstatSync, readdirSync, realpathSync, rmSync, statSync } from "node:fs";
import path from "node:path";

export const KEEP_MS = 7 * 24 * 3600 * 1000;

/** Makes `file` read-only when it is one of the copies under `openDir`; anything else is left alone. `file` is a real path. */
export function lockCopy(file: string, openDir: string): void {
  try {
    if (!file.startsWith(realpathSync(openDir) + path.sep)) return;
    chmodSync(file, statSync(file).mode & 0o555);
  } catch {
    /* no copies yet, or a file system without permissions: it is opened as it is */
  }
}

/** Removes what is older than a week in OpenSvn's own temp folder. Links are removed, never followed. */
export function sweepCopies(openDir: string, now = Date.now()): void {
  try {
    if (!lstatSync(openDir).isDirectory()) return;
    for (const name of readdirSync(openDir)) {
      const entry = path.join(openDir, name);
      try {
        if (now - lstatSync(entry).mtimeMs > KEEP_MS) rmSync(entry, { recursive: true, force: true });
      } catch {
        /* in use: next start */
      }
    }
  } catch {
    /* nothing has been opened yet */
  }
}
