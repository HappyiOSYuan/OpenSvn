// Which language a run without lang.json starts with. An earlier version of the app spoke only
// Chinese, so whoever already used it keeps Chinese; a fresh install follows the system.
import type { LangSetting } from "../src/i18n/core.ts";

/** Files in userData that only a run of the app itself writes (Electron's own files do not count). */
const LEFT_BY_US = ["workspaces.json", "settings.json", "cmdlog.sqlite", "update-prefs.json", "notify-prefs.json"];

export const firstRunSetting = (exists: (name: string) => boolean): LangSetting => (LEFT_BY_US.some(exists) ? "zh" : "system");
