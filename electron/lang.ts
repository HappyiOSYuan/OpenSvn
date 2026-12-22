// The language setting (main process): kept in userData/lang.json, told to the page, the
// backend and everything in the main process.
import { app, BrowserWindow, ipcMain } from "electron";
import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { getLang, isLangSetting, resolveLang, setLang, type LangSetting } from "../src/i18n/core.ts";
import type { LangState } from "../src/api/langTypes";

let setting: LangSetting = "system";
const file = () => path.join(app.getPath("userData"), "lang.json");
const systemLocale = () => app.getPreferredSystemLanguages()[0] ?? app.getLocale();
const state = (): LangState => ({ setting, lang: getLang() });

/** Before the first window and the backend: the first frame is already in the right language. */
export function initLang(changed: () => void): void {
  try {
    const saved = (JSON.parse(readFileSync(file(), "utf8")) as { language?: unknown }).language;
    if (isLangSetting(saved)) setting = saved;
  } catch {
    /* first run: follow the system */
  }
  setLang(resolveLang(setting, systemLocale()));
  ipcMain.on("lang:get", (event) => {
    event.returnValue = state();
  });
  ipcMain.handle("lang:set", (_event, next: unknown): LangState => {
    if (!isLangSetting(next)) return state();
    setting = next;
    try {
      writeFileSync(file(), JSON.stringify({ language: next }));
    } catch {
      /* the setting just does not persist */
    }
    setLang(resolveLang(setting, systemLocale()));
    for (const win of BrowserWindow.getAllWindows()) if (!win.isDestroyed()) win.webContents.send("lang:state", state());
    changed();
    return state();
  });
}
