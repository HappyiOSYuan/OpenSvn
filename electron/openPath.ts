// What "open with the default application" may do with a path sent by the page. No Electron here, so it can be tested.
import { realpathSync, statSync } from "node:fs";
import path from "node:path";
import { t } from "../src/i18n/core.ts";

export type OpenDecision = { action: "open" | "confirm"; path: string } | { action: "reject"; reason: string };

/** Extensions the system runs (or installs / mounts) instead of just showing. */
const RUNNABLE = new Set(
  [
    // Windows
    "exe bat cmd com pif scr cpl msi msp mst msc msix msixbundle appx appxbundle appinstaller application appref-ms gadget",
    "ps1 ps1xml psm1 psd1 vb vbs vbe js jse ws wsf wsh wsc sct scf hta jar jnlp reg inf lnk url chm hlp diagcab settingcontent-ms library-ms search-ms py pyw pyz",
    // macOS and Linux
    "app sh bash zsh csh ksh fish command tool terminal workflow action scpt scptd applescript pkg mpkg dmg iso img",
    "fileloc inetloc webloc mobileconfig prefpane saver pl rb run appimage desktop",
  ]
    .join(" ")
    .split(" "),
);

export function decideOpen(target: unknown, opts: { home: string; platform: NodeJS.Platform }): OpenDecision {
  const reject = (reason: string): OpenDecision => ({ action: "reject", reason });
  if (typeof target !== "string" || !path.isAbsolute(target)) return reject(t("路径无效"));
  let real: string;
  let stat: ReturnType<typeof statSync>;
  try {
    real = realpathSync(target);
    stat = statSync(real);
  } catch {
    return reject(t("文件不存在或无法读取"));
  }
  if (stat.isDirectory()) {
    // The one folder that may be opened: the macOS Trash.
    if (opts.platform === "darwin" && real === path.join(realpathSync(opts.home), ".Trash")) return { action: "open", path: real };
    return reject(/\.app$/i.test(real) ? t("不能在这里打开应用程序") : t("只能打开文件，不能打开文件夹"));
  }
  if (!stat.isFile()) return reject(t("只能打开普通文件"));
  // Windows ignores trailing dots and spaces ("a.exe." runs as a.exe).
  const name = path.basename(real).replace(/[. ]+$/, "");
  const dot = name.lastIndexOf(".");
  const runnable = RUNNABLE.has(name.slice(dot + 1).toLowerCase()) && dot >= 0;
  const bareExecutable = opts.platform !== "win32" && dot <= 0 && (Number(stat.mode) & 0o111) !== 0;
  return { action: runnable || bareExecutable ? "confirm" : "open", path: real };
}
