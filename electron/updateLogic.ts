// Pure helpers of the updater: version compare, electron-builder update ymls, checksum, install script.
// No electron imports and only erasable TypeScript, so scripts/ and the tests can run this file with plain node.
import { t } from "../src/i18n/core.ts";
import type { UpdatePrefs } from "../src/api/updateTypes";
import { createHash } from "node:crypto";
import { createReadStream } from "node:fs";

// ---- versions ----

interface Semver {
  core: number[];
  pre: string[];
}

export function parseSemver(input: string): Semver | null {
  const m = /^v?(\d+)\.(\d+)\.(\d+)(?:-([0-9A-Za-z.-]+))?(?:\+[0-9A-Za-z.-]+)?$/.exec(input.trim());
  if (!m) return null;
  return { core: [Number(m[1]), Number(m[2]), Number(m[3])], pre: m[4] ? m[4].split(".") : [] };
}

/** -1, 0 or 1; null when either side is not a version. A pre-release sorts before its release. */
export function compareSemver(a: string, b: string): -1 | 0 | 1 | null {
  const x = parseSemver(a);
  const y = parseSemver(b);
  if (!x || !y) return null;
  for (let i = 0; i < 3; i++) if (x.core[i] !== y.core[i]) return x.core[i] < y.core[i] ? -1 : 1;
  if (x.pre.length === 0 && y.pre.length === 0) return 0;
  if (x.pre.length === 0) return 1;
  if (y.pre.length === 0) return -1;
  for (let i = 0; i < Math.max(x.pre.length, y.pre.length); i++) {
    const p = x.pre[i];
    const q = y.pre[i];
    if (p === undefined) return -1;
    if (q === undefined) return 1;
    if (p === q) continue;
    const pn = /^\d+$/.test(p);
    const qn = /^\d+$/.test(q);
    if (pn && qn) return Number(p) < Number(q) ? -1 : 1;
    if (pn) return -1;
    if (qn) return 1;
    return p < q ? -1 : 1;
  }
  return 0;
}

export const isNewer = (candidate: string, current: string): boolean => compareSemver(candidate, current) === 1;

// ---- update ymls (latest-mac.yml / latest.yml written by electron-builder) ----

export interface UpdateFile {
  url: string;
  sha512: string;
  size: number;
}

export interface UpdateYml {
  version: string;
  files: UpdateFile[];
  releaseDate: string;
}

const unquote = (v: string): string => {
  const t = v.trim();
  return (t.startsWith("'") && t.endsWith("'") && t.length >= 2) || (t.startsWith('"') && t.endsWith('"') && t.length >= 2) ? t.slice(1, -1) : t;
};

/** The small YAML subset electron-builder writes: top-level scalars and a `files:` list of scalar maps. */
export function parseUpdateYml(text: string): UpdateYml {
  const top: Record<string, string> = {};
  const files: Record<string, string>[] = [];
  let inFiles = false;
  let cur: Record<string, string> | null = null;
  for (const raw of text.split(/\r?\n/)) {
    if (!raw.trim() || raw.trim().startsWith("#")) continue;
    const indented = /^\s/.test(raw);
    if (!indented) {
      inFiles = false;
      cur = null;
      const m = /^([A-Za-z0-9_]+):\s*(.*)$/.exec(raw);
      if (!m) continue;
      if (m[1] === "files") inFiles = true;
      else top[m[1]] = unquote(m[2]);
      continue;
    }
    if (!inFiles) continue;
    const item = /^\s*-\s+([A-Za-z0-9_]+):\s*(.*)$/.exec(raw);
    if (item) {
      cur = { [item[1]]: unquote(item[2]) };
      files.push(cur);
      continue;
    }
    const field = /^\s+([A-Za-z0-9_]+):\s*(.*)$/.exec(raw);
    if (field && cur) cur[field[1]] = unquote(field[2]);
  }
  if (!top.version) throw new Error("update yml has no version");
  const list: UpdateFile[] = files
    .filter((f) => f.url && f.sha512)
    .map((f) => ({ url: f.url, sha512: f.sha512, size: Number(f.size) || 0 }));
  if (list.length === 0 && top.path && top.sha512) list.push({ url: top.path, sha512: top.sha512, size: 0 });
  return { version: top.version, files: list, releaseDate: top.releaseDate ?? "" };
}

/** One yml with every architecture's files. All inputs must be the same version; later duplicates of a url are dropped. */
export function mergeUpdateYmls(ymls: UpdateYml[]): UpdateYml {
  if (ymls.length === 0) throw new Error("nothing to merge");
  const version = ymls[0].version;
  const files: UpdateFile[] = [];
  for (const y of ymls) {
    if (y.version !== version) throw new Error(`versions differ: ${version} vs ${y.version}`);
    for (const f of y.files) if (!files.some((g) => g.url === f.url)) files.push(f);
  }
  const releaseDate = ymls.map((y) => y.releaseDate).filter(Boolean).sort().pop() ?? "";
  return { version, files, releaseDate };
}

export function serializeUpdateYml(y: UpdateYml): string {
  const lines = [`version: ${y.version}`, "files:"];
  for (const f of y.files) lines.push(`  - url: ${f.url}`, `    sha512: ${f.sha512}`, `    size: ${f.size}`);
  const first = y.files.find((f) => f.url.endsWith(".zip")) ?? y.files[0];
  if (first) lines.push(`path: ${first.url}`, `sha512: ${first.sha512}`);
  if (y.releaseDate) lines.push(`releaseDate: '${y.releaseDate}'`);
  return lines.join("\n") + "\n";
}

/** The mac zip for this architecture (names are `OpenSvn-<version>-mac-<arch>.zip`). */
export function pickMacZip(y: UpdateYml, arch: string): UpdateFile | null {
  return y.files.find((f) => f.url.endsWith(`-mac-${arch}.zip`)) ?? null;
}

// ---- checksum ----

/** sha512 of a file as base64, the form electron-builder writes into the yml. */
export function sha512File(file: string): Promise<string> {
  return new Promise((resolve, reject) => {
    const hash = createHash("sha512");
    createReadStream(file)
      .on("data", (chunk) => hash.update(chunk))
      .on("error", reject)
      .on("end", () => resolve(hash.digest("base64")));
  });
}

// ---- where the app lives ----

/** `/X/OpenSvn.app/Contents/MacOS/OpenSvn` -> `/X/OpenSvn.app`; null when the path is not inside a .app. */
export function appBundleFromExe(exe: string): string | null {
  const i = exe.indexOf(".app/Contents/");
  return i < 0 ? null : exe.slice(0, i + 4);
}

export type LocationCheck = { ok: true } | { ok: false; reason: string; code: "dmg" | "dir" };

/** Whether the running .app can be replaced in place. `canWrite(dir)` answers for the parent folder. */
export function checkReplaceLocation(bundle: string | null, canWrite: (dir: string) => boolean): LocationCheck {
  if (!bundle) return { ok: false, reason: t("不是从应用包里运行的"), code: "dir" };
  if (bundle.startsWith("/Volumes/")) return { ok: false, reason: t("应用在磁盘映像或外接磁盘上，请先拖到「应用程序」文件夹"), code: "dmg" };
  if (bundle.includes("/AppTranslocation/")) return { ok: false, reason: t("应用被系统隔离运行，请先把它拖到「应用程序」文件夹再打开"), code: "dmg" };
  const parent = bundle.slice(0, bundle.lastIndexOf("/")) || "/";
  if (!canWrite(parent)) return { ok: false, reason: t("无法写入应用所在位置"), code: "dir" };
  return { ok: true };
}

// ---- info.plist ----

/** A string value of an XML Info.plist. */
export function plistString(xml: string, key: string): string | null {
  const esc = key.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const m = new RegExp(`<key>${esc}</key>\\s*<string>([^<]*)</string>`).exec(xml);
  return m ? m[1] : null;
}

// ---- install script ----

/** Single-quote for /bin/sh. */
export const shQuote = (s: string): string => `'${s.replace(/'/g, `'\\''`)}'`;

export interface InstallScriptInput {
  pid: number;
  /** The running app, replaced in place. */
  oldApp: string;
  /** The verified new app (unpacked in the temp folder). */
  newApp: string;
  /** Where the old app goes (a name in the Trash). */
  trashApp: string;
  /** Open the new app afterwards (not when the update runs because the user quit). */
  relaunch: boolean;
  /** Arguments to pass to the relaunched app (a forwarded --user-data-dir). */
  openArgs: string[];
  logFile: string;
}

/** The shell script that swaps the app after this process has exited. Any failure leaves the old app in place. */
export function buildInstallScript(i: InstallScriptInput): string {
  const q = shQuote;
  const openNew = i.relaunch ? `open -n ${q(i.oldApp)}${i.openArgs.length ? " --args " + i.openArgs.map(q).join(" ") : ""}` : ":";
  const openOld = i.relaunch ? `open -n ${q(i.oldApp)}${i.openArgs.length ? " --args " + i.openArgs.map(q).join(" ") : ""}` : ":";
  return `#!/bin/sh
# Written by OpenSvn: swaps the app after it quit. Failure leaves the old app where it was.
PID=${Math.trunc(i.pid)}
OLD=${q(i.oldApp)}
NEW=${q(i.newApp)}
TRASH=${q(i.trashApp)}
STAGE="$OLD.opensvn-new"
LOG=${q(i.logFile)}
log() { echo "$(date '+%H:%M:%S') $*" >> "$LOG"; }
n=0
while kill -0 "$PID" 2>/dev/null; do
  n=$((n+1))
  if [ "$n" -gt 60 ]; then log "old process still running, giving up"; exit 1; fi
  sleep 0.5
done
rm -rf "$STAGE"
if ! ditto "$NEW" "$STAGE"; then
  log "copy to $STAGE failed"; rm -rf "$STAGE"; ${openOld}; exit 1
fi
mkdir -p "$(dirname "$TRASH")"
if ! mv "$OLD" "$TRASH"; then
  log "moving old app to the trash failed"; rm -rf "$STAGE"; ${openOld}; exit 1
fi
if ! mv "$STAGE" "$OLD"; then
  log "moving new app into place failed, restoring"; mv "$TRASH" "$OLD"; rm -rf "$STAGE"; ${openOld}; exit 1
fi
xattr -dr com.apple.quarantine "$OLD" 2>/dev/null
rm -rf "$NEW"
log "updated"
${openNew}
exit 0
`;
}

/** `OpenSvn 2.6.1.app`, or with a timestamp when that name is taken. */
export function trashName(version: string, taken: (name: string) => boolean, now: Date = new Date()): string {
  const base = `OpenSvn ${version}`;
  if (!taken(`${base}.app`)) return `${base}.app`;
  const p = (n: number) => String(n).padStart(2, "0");
  const stamp = `${now.getFullYear()}${p(now.getMonth() + 1)}${p(now.getDate())}-${p(now.getHours())}${p(now.getMinutes())}${p(now.getSeconds())}`;
  return `${base} ${stamp}.app`;
}

/** Saved preferences on top of the defaults: a missing or wrong-typed value keeps what `base` has. */
export function mergeUpdatePrefs(base: UpdatePrefs, raw: unknown): UpdatePrefs {
  const next = { ...base };
  if (!raw || typeof raw !== "object") return next;
  const r = raw as Record<string, unknown>;
  for (const key of Object.keys(base) as (keyof UpdatePrefs)[]) if (typeof r[key] === typeof base[key]) Object.assign(next, { [key]: r[key] });
  return next;
}
