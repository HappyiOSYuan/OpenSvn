// Update reminder and self-update (main process).
// Windows: electron-updater's NsisUpdater (per-user NSIS install). macOS: the app is only ad-hoc signed, so Squirrel.Mac cannot be
// used; the zip of the release is downloaded, verified (sha512) and unpacked here, and a small shell script swaps the app after quit.
// Only api.github.com / github.com / *.githubusercontent.com are contacted (or OPENSVN_UPDATE_FEED, for tests), with a generic User-Agent.
import { app, BrowserWindow, ipcMain, shell } from "electron";
import { execFile, spawn } from "node:child_process";
import { createWriteStream, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync, accessSync, constants, renameSync, chmodSync, statSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import { promisify } from "node:util";
import { DEFAULT_UPDATE_PREFS, type UpdateErrorKind, type UpdateRelease, type UpdateInstallResult, type UpdatePrefs, type UpdateSnapshot, type UpdateState } from "../src/api/updateTypes";
import { installAtQuit } from "./closeIntent";
import { t } from "../src/i18n/core.ts";
import {
  appBundleFromExe,
  buildInstallScript,
  checkReplaceLocation,
  isNewer,
  mergeUpdatePrefs,
  parseUpdateYml,
  pickMacZip,
  plistString,
  sha512File,
  trashName,
  type UpdateFile,
  type UpdateYml,
} from "./updateLogic";

const execFileP = promisify(execFile);

const OWNER = "HappyiOSYuan";
const REPO = "OpenSvn";
const RELEASES_PAGE = `https://github.com/${OWNER}/${REPO}/releases/latest`;
const USER_AGENT = "OpenSvn-Updater";
const FIRST_CHECK_MS = 30_000;
const CHECK_EVERY_MS = 6 * 60 * 60 * 1000;
const ALLOWED_HOSTS = [/^api\.github\.com$/, /^github\.com$/, /(^|\.)githubusercontent\.com$/];

const feedEnv = process.env.OPENSVN_UPDATE_FEED?.trim() || "";

/** What a check found: enough to download and to show. */
interface Found {
  version: string;
  notes: string;
  date: string;
  size: number;
  htmlUrl: string;
  /** mac: the zip of this architecture. */
  zip: UpdateFile | null;
  zipUrl: string;
  assets: { name: string; size: number }[];
}

class UpdateError extends Error {
  constructor(
    readonly errorKind: UpdateErrorKind,
    /** The message in the current language. */
    readonly say: () => string,
    readonly extra: { reason?: "dmg" | "dir" | "admin"; path?: string } = {},
  ) {
    super(say());
  }
}

// ---- transport ----

function assertAllowed(url: string): void {
  const u = new URL(url);
  if (feedEnv) return;
  if (u.protocol !== "https:" || !ALLOWED_HOSTS.some((re) => re.test(u.hostname))) throw new UpdateError("other", () => t("不允许访问 {host}", { host: u.hostname }));
}

const fileUrlPath = (url: string): string => decodeURIComponent(new URL(url).pathname);

async function fetchText(url: string, signal?: AbortSignal): Promise<string> {
  assertAllowed(url);
  if (url.startsWith("file:")) {
    try {
      return readFileSync(fileUrlPath(url), "utf8");
    } catch {
      throw new UpdateError("network", () => t("读取更新源失败"));
    }
  }
  let res: Response;
  try {
    res = await fetch(url, { headers: { "User-Agent": USER_AGENT, Accept: "application/vnd.github+json, */*" }, signal });
  } catch (e) {
    if ((e as Error)?.name === "AbortError") throw e;
    throw new UpdateError("network", () => t("无法连接更新服务器，请检查网络"));
  }
  if (!res.ok) throw new UpdateError("network", () => (res.status === 403 || res.status === 429 ? t("更新服务器暂时拒绝了请求，请稍后再试") : t("更新服务器返回 {status}", { status: res.status })));
  return res.text();
}

/** Stream a url (http or file) into `dest`, reporting bytes. */
async function download(url: string, dest: string, signal: AbortSignal, onBytes: (bytes: number, total: number) => void): Promise<void> {
  assertAllowed(url);
  const out = createWriteStream(dest);
  const finish = (): Promise<void> => new Promise((resolve, reject) => out.end((e: Error | null | undefined) => (e ? reject(e) : resolve())));
  const abortIfNeeded = () => {
    if (signal.aborted) throw new DOMException("aborted", "AbortError");
  };
  try {
    if (url.startsWith("file:")) {
      const src = fileUrlPath(url);
      const total = statSync(src).size;
      const { createReadStream } = await import("node:fs");
      let bytes = 0;
      for await (const chunk of createReadStream(src)) {
        abortIfNeeded();
        if (!out.write(chunk)) await new Promise<void>((r) => out.once("drain", () => r()));
        bytes += (chunk as Buffer).length;
        onBytes(bytes, total);
      }
    } else {
      let res: Response;
      try {
        res = await fetch(url, { headers: { "User-Agent": USER_AGENT }, signal });
      } catch (e) {
        if ((e as Error)?.name === "AbortError") throw e;
        throw new UpdateError("network", () => t("无法连接下载服务器，请检查网络"));
      }
      if (!res.ok || !res.body) throw new UpdateError("network", () => t("下载服务器返回 {status}", { status: res.status }));
      const total = Number(res.headers.get("content-length")) || 0;
      let bytes = 0;
      const reader = res.body.getReader();
      for (;;) {
        let r: ReadableStreamReadResult<Uint8Array>;
        try {
          r = await reader.read();
        } catch (e) {
          if ((e as Error)?.name === "AbortError") throw e;
          throw new UpdateError("network", () => t("下载中断，网络可能断开了"));
        }
        if (r.done) break;
        abortIfNeeded();
        if (!out.write(r.value)) await new Promise<void>((resolve) => out.once("drain", () => resolve()));
        bytes += r.value.length;
        onBytes(bytes, total);
      }
    }
    await finish();
  } catch (e) {
    out.destroy();
    throw e;
  }
}

// ---- the updater ----

type Deps = { isBusy: () => boolean; blocksRestart: () => boolean };

class Updater {
  private state: UpdateState = { kind: "idle" };
  /** The message of the error in `state`, to say it again after a language switch. */
  private sayError: (() => string) | null = null;
  private prefs: UpdatePrefs = { ...DEFAULT_UPDATE_PREFS };
  private found: Found | null = null;
  private abort: AbortController | null = null;
  private timer: ReturnType<typeof setInterval> | null = null;
  private installStarted = false;
  /** "Restart to update" was pressed; the install starts once the app really quits. */
  private installRequested = false;
  /** The last automatic check failed (kept out of the state so the sidebar stays quiet). */
  private lastCheckError = "";
  private lastCheckedAt = 0;
  /** Bytes of the current download (kept for the error message). */
  private dlBytes = 0;
  /** mac: the unpacked, verified new app. */
  private readyApp: string | null = null;
  /** win: electron-updater instance and its cancel token. */
  private nsis: import("electron-updater").NsisUpdater | null = null;
  private nsisCancel: import("electron-updater").CancellationToken | null = null;
  private readonly prefsFile = path.join(app.getPath("userData"), "update-prefs.json");

  constructor(private readonly deps: Deps) {
    this.loadPrefs();
  }

  readonly enabled = app.isPackaged || !!feedEnv;
  private get mac(): boolean {
    return process.platform === "darwin";
  }

  // -- state --

  snapshot(): UpdateSnapshot {
    const f = this.found;
    const release: UpdateRelease | null = f ? { version: f.version, notes: f.notes, date: f.date, size: f.size, assets: f.assets } : null;
    const state: UpdateState = this.state.kind === "error" && this.sayError ? { ...this.state, message: this.sayError() } : this.state;
    return { state, prefs: this.prefs, current: app.getVersion(), enabled: this.enabled, lastCheckError: this.lastCheckError, release, lastCheckedAt: this.lastCheckedAt, platform: this.mac ? "mac" : "win" };
  }

  private set(state: UpdateState): void {
    this.state = state;
    this.push();
  }

  /** The language changed. */
  relabel(): void {
    this.push();
  }

  private lastPush = 0;
  private push(force = true): void {
    const now = Date.now();
    if (!force && now - this.lastPush < 100) return;
    this.lastPush = now;
    const snap = this.snapshot();
    for (const win of BrowserWindow.getAllWindows()) if (!win.isDestroyed()) win.webContents.send("update:state", snap);
  }

  private fail(e: unknown, version?: string, phase: "check" | "download" = "download"): void {
    const fallbackUrl = this.found?.htmlUrl || RELEASES_PAGE;
    const bytes = this.dlBytes || undefined;
    this.sayError = e instanceof UpdateError ? e.say : null;
    if (e instanceof UpdateError) this.set({ kind: "error", errorKind: e.errorKind, message: e.message, fallbackUrl, version, phase, bytes, ...e.extra });
    else this.set({ kind: "error", errorKind: "other", message: e instanceof Error ? e.message : String(e), fallbackUrl, version, phase, bytes });
  }

  // -- prefs --

  private loadPrefs(): void {
    try {
      this.prefs = mergeUpdatePrefs(DEFAULT_UPDATE_PREFS, JSON.parse(readFileSync(this.prefsFile, "utf8")));
    } catch {
      /* first run or unreadable: defaults */
    }
  }

  setPrefs(patch: Partial<UpdatePrefs>): UpdatePrefs {
    const next = mergeUpdatePrefs(this.prefs, patch);
    this.prefs = next;
    try {
      writeFileSync(this.prefsFile, JSON.stringify(next, null, 2));
    } catch {
      /* the setting just does not persist */
    }
    if (this.nsis) this.nsis.autoInstallOnAppQuit = next.update_install_on_quit;
    this.push();
    return next;
  }

  // -- schedule --

  start(): void {
    if (!this.enabled) return;
    this.cleanOldDownloads();
    setTimeout(() => void this.scheduled(), FIRST_CHECK_MS).unref();
    this.timer = setInterval(() => void this.scheduled(), CHECK_EVERY_MS);
    this.timer.unref();
  }

  private async scheduled(): Promise<void> {
    if (!this.prefs.update_auto_check) return;
    await this.check(true);
  }

  // -- check --

  async check(auto = false): Promise<void> {
    if (!this.enabled) return;
    if (this.state.kind === "checking" || this.state.kind === "downloading" || this.installStarted || this.installRequested) return;
    if (this.state.kind === "ready" && auto) return;
    const before = this.state;
    this.set({ kind: "checking" });
    try {
      const found = await this.fetchFound();
      this.found = found;
      this.lastCheckError = "";
      this.lastCheckedAt = Date.now();
      if (before.kind === "ready" && before.version === found.version) {
        this.set(before);
        return;
      }
      if (!isNewer(found.version, app.getVersion())) {
        this.set({ kind: "up-to-date", checkedAt: Date.now() });
        return;
      }
      if (auto && this.prefs.update_skipped_version === found.version) {
        this.set({ kind: "up-to-date", checkedAt: Date.now() });
        return;
      }
      const blocked = this.locationError();
      if (blocked) {
        this.fail(blocked, found.version, "check");
        return;
      }
      this.set({ kind: "available", version: found.version, notes: found.notes, date: found.date, size: found.size });
      if (this.prefs.update_auto_download && this.prefs.update_skipped_version !== found.version) void this.startDownload();
    } catch (e) {
      if (auto) {
        this.lastCheckError = e instanceof Error ? e.message : String(e);
        this.set(before);
      }
      else this.fail(e, undefined, "check");
    }
  }

  private async fetchFound(): Promise<Found> {
    const arch = process.arch === "arm64" ? "arm64" : "x64";
    const ymlName = this.mac ? "latest-mac.yml" : "latest.yml";
    let assets: { name: string; url: string; size?: number }[] = [];
    let notes = "";
    let date = "";
    let htmlUrl = RELEASES_PAGE;
    let base = "";
    if (feedEnv) {
      base = feedEnv.endsWith("/") ? feedEnv : feedEnv + "/";
      try {
        const meta = JSON.parse(await fetchText(base + "release.json")) as { notes?: string; date?: string };
        notes = meta.notes ?? "";
        date = meta.date ?? "";
      } catch {
        /* the notes file is optional */
      }
    } else {
      const rel = JSON.parse(await fetchText(`https://api.github.com/repos/${OWNER}/${REPO}/releases/latest`)) as {
        body?: string;
        published_at?: string;
        html_url?: string;
        assets?: { name: string; browser_download_url: string; size?: number }[];
      };
      notes = rel.body ?? "";
      date = rel.published_at ?? "";
      htmlUrl = rel.html_url || RELEASES_PAGE;
      assets = (rel.assets ?? []).map((a) => ({ name: a.name, url: a.browser_download_url, size: a.size }));
    }
    const urlOf = (name: string): string => (feedEnv ? base + encodeURIComponent(name) : (assets.find((a) => a.name === name)?.url ?? ""));
    const ymlUrl = urlOf(ymlName);
    if (!ymlUrl) throw new UpdateError("other", () => t("这个版本没有提供 {file}", { file: ymlName }));
    const yml: UpdateYml = parseUpdateYml(await fetchText(ymlUrl));
    if (!date) date = yml.releaseDate;
    if (this.mac) {
      const zip = pickMacZip(yml, arch);
      if (!zip) throw new UpdateError("other", () => t("这个版本没有 {arch} 的更新包", { arch }));
      return { version: yml.version, notes, date, size: zip.size, htmlUrl, zip, zipUrl: urlOf(zip.url), assets: this.installers(yml, assets) };
    }
    const exe = yml.files.find((f) => f.url.endsWith(".exe"));
    return { version: yml.version, notes, date, size: exe?.size ?? 0, htmlUrl, zip: null, zipUrl: "", assets: this.installers(yml, assets) };
  }

  /** The installer files of the release (dmg, exe) with their sizes, for the notes panel. */
  private installers(yml: UpdateYml, assets: { name: string; url: string; size?: number }[]): { name: string; size: number }[] {
    const fromAssets = assets.filter((a) => /\.(dmg|exe)$/i.test(a.name)).map((a) => ({ name: a.name, size: a.size ?? 0 }));
    if (fromAssets.length) return fromAssets;
    return yml.files.filter((f) => /\.(dmg|exe)$/i.test(f.url)).map((f) => ({ name: f.url, size: f.size }));
  }

  // -- download --

  async startDownload(): Promise<void> {
    if (!this.found || this.state.kind === "downloading" || this.installStarted || this.installRequested) return;
    if (!(this.state.kind === "available" || this.state.kind === "error")) return;
    const found = this.found;
    this.abort = new AbortController();
    this.dlBytes = 0;
    try {
      if (this.mac) await this.downloadMac(found, this.abort.signal);
      else await this.downloadWin(found);
    } catch (e) {
      if ((e as Error)?.name === "AbortError" || (e as Error)?.message === "cancelled") {
        this.set({ kind: "available", version: found.version, notes: found.notes, date: found.date, size: found.size });
      } else this.fail(e, found.version);
    } finally {
      this.abort = null;
    }
  }

  cancel(): void {
    this.abort?.abort();
    this.nsisCancel?.cancel();
  }

  private tracker(version: string) {
    let lastBytes = 0;
    let lastAt = Date.now();
    let speed = 0;
    return (bytes: number, total: number) => {
      const now = Date.now();
      if (now - lastAt >= 500) {
        speed = ((bytes - lastBytes) * 1000) / (now - lastAt);
        lastBytes = bytes;
        lastAt = now;
      }
      const percent = total > 0 ? Math.min(100, (bytes / total) * 100) : 0;
      this.dlBytes = bytes;
      this.state = { kind: "downloading", version, percent, bytes, total, speed };
      this.push(false);
    };
  }

  private updateDir(version: string): string {
    return path.join(app.getPath("temp"), "opensvn-update", version);
  }

  private location() {
    return checkReplaceLocation(appBundleFromExe(app.getPath("exe")), (dir) => {
      try {
        accessSync(dir, constants.W_OK);
        return true;
      } catch {
        return false;
      }
    });
  }

  /** Why this install cannot update itself, as an error to show; null when it can. */
  private locationError(): UpdateError | null {
    const exe = app.getPath("exe");
    if (this.mac) {
      const loc = this.location();
      if (loc.ok) return null;
      return new UpdateError("location", () => this.macLocationReason() ?? loc.reason, { reason: loc.code, path: appBundleFromExe(exe) ?? exe });
    }
    const dir = path.dirname(exe);
    try {
      accessSync(dir, constants.W_OK);
      return null;
    } catch {
      return new UpdateError("location", () => t("没有权限替换安装目录里的 OpenSvn"), { reason: "admin", path: dir });
    }
  }

  private async downloadMac(found: Found, signal: AbortSignal): Promise<void> {
    const zip = found.zip;
    if (!zip) throw new UpdateError("other", () => t("没有可用的更新包"));
    const blocked = this.locationError();
    if (blocked) throw blocked;
    const dir = this.updateDir(found.version);
    const unpacked = path.join(dir, "unpacked");
    const marker = path.join(dir, ".verified");
    const newApp = path.join(unpacked, "OpenSvn.app");
    if (existsSync(marker) && (await this.checkBundle(newApp, found.version).then(() => true, () => false))) {
      this.readyApp = newApp;
      this.set({ kind: "ready", version: found.version });
      return;
    }
    rmSync(dir, { recursive: true, force: true });
    mkdirSync(dir, { recursive: true });
    const zipPath = path.join(dir, path.basename(zip.url));
    const part = zipPath + ".part";
    const progress = this.tracker(found.version);
    this.set({ kind: "downloading", version: found.version, percent: 0, bytes: 0, total: zip.size, speed: 0 });
    try {
      await download(found.zipUrl, part, signal, (b, t) => progress(b, t || zip.size));
    } catch (e) {
      rmSync(part, { force: true });
      throw e;
    }
    renameSync(part, zipPath);
    const digest = await sha512File(zipPath);
    if (digest !== zip.sha512) {
      rmSync(dir, { recursive: true, force: true });
      throw new UpdateError("verify", () => t("校验失败：下载的文件与发布的不一致，已删除，请重试"));
    }
    try {
      await execFileP("ditto", ["-x", "-k", zipPath, unpacked]);
      await this.checkBundle(newApp, found.version);
    } catch (e) {
      rmSync(dir, { recursive: true, force: true });
      throw e instanceof UpdateError ? e : new UpdateError("verify", () => t("校验失败：更新包无法解压"));
    }
    writeFileSync(marker, found.version);
    this.readyApp = newApp;
    this.set({ kind: "ready", version: found.version });
  }

  /** The unpacked app must be OpenSvn (same bundle id) at the target version. */
  private async checkBundle(appDir: string, version: string): Promise<void> {
    let xml: string;
    try {
      xml = (await execFileP("plutil", ["-convert", "xml1", "-o", "-", path.join(appDir, "Contents", "Info.plist")])).stdout;
    } catch {
      throw new UpdateError("verify", () => t("校验失败：更新包里没有应用"));
    }
    if (plistString(xml, "CFBundleIdentifier") !== "com.opensvn.app") throw new UpdateError("verify", () => t("校验失败：更新包不是 OpenSvn"));
    if (plistString(xml, "CFBundleShortVersionString") !== version) throw new UpdateError("verify", () => t("校验失败：更新包的版本不对"));
  }

  private async downloadWin(found: Found): Promise<void> {
    const { NsisUpdater, CancellationToken } = await import("electron-updater");
    const u = new NsisUpdater(feedEnv ? { provider: "generic", url: feedEnv.endsWith("/") ? feedEnv : feedEnv + "/" } : undefined);
    u.autoDownload = false;
    u.autoInstallOnAppQuit = this.prefs.update_install_on_quit;
    u.allowPrerelease = false;
    u.logger = null;
    this.nsis = u;
    const progress = this.tracker(found.version);
    this.set({ kind: "downloading", version: found.version, percent: 0, bytes: 0, total: found.size, speed: 0 });
    u.on("download-progress", (p: { transferred: number; total: number }) => progress(p.transferred, p.total));
    const token = new CancellationToken();
    this.nsisCancel = token;
    try {
      const r = await u.checkForUpdates();
      if (!r || !r.isUpdateAvailable) throw new UpdateError("other", () => t("没有可用的更新"));
      await u.downloadUpdate(token);
    } catch (e) {
      if (token.cancelled) throw new Error("cancelled");
      const msg = e instanceof Error ? e.message : String(e);
      if (/EPERM|EACCES/.test(msg)) throw new UpdateError("location", () => t("没有权限替换安装目录里的 OpenSvn"), { reason: "admin", path: path.dirname(app.getPath("exe")) });
      if (/sha512|checksum/i.test(msg)) throw new UpdateError("verify", () => t("校验失败：下载的文件与发布的不一致，请重试"));
      if (/ENOTFOUND|ECONN|ETIMEDOUT|net::|socket|network/i.test(msg)) throw new UpdateError("network", () => t("无法连接下载服务器，请检查网络"));
      throw new UpdateError("other", () => msg);
    } finally {
      this.nsisCancel = null;
    }
    this.set({ kind: "ready", version: found.version });
  }

  // -- install --

  install(): UpdateInstallResult {
    if (this.state.kind !== "ready") return { ok: false, message: t("没有已下载的更新") };
    if (this.deps.blocksRestart()) return { ok: false, busy: true, message: t("正在进行 SVN 操作，完成后再重启更新") };
    if (this.installStarted) return { ok: true };
    const err = this.mac ? this.macInstallBlocked() : this.nsis ? null : t("更新程序未就绪");
    if (err) return { ok: false, message: err };
    // Nothing is started yet: a window may still refuse to close (unsaved work).
    this.installRequested = true;
    app.quit();
    return { ok: true };
  }

  /** The user chose to stay: a later ordinary quit must not relaunch. */
  cancelInstall(): void {
    this.installRequested = false;
  }

  /** Called at `will-quit`. Returns what starts the install, to run when the backend has stopped. */
  onQuit(): () => void {
    const how = installAtQuit({ requested: this.installRequested, started: this.installStarted, ready: this.state.kind === "ready", onQuit: this.prefs.update_install_on_quit, busy: this.deps.isBusy() });
    return () => {
      if (!how) return;
      if (this.mac) this.spawnMacInstall(how === "relaunch");
      // Windows, "quiet": electron-updater installs on quit by itself (autoInstallOnAppQuit).
      else if (how === "relaunch" && this.nsis) {
        this.installStarted = true;
        this.nsis.quitAndInstall(false, true);
      }
    };
  }

  private macLocationReason(): string | null {
    const loc = this.location();
    return loc.ok ? null : loc.reason;
  }

  private macInstallBlocked(): string | null {
    const bundle = appBundleFromExe(app.getPath("exe"));
    if (!bundle || !this.readyApp || !existsSync(this.readyApp)) return t("更新包已不在，请重新下载");
    const loc = this.location();
    return loc.ok ? null : loc.reason;
  }

  /** Starts the swap script. Returns an error text, or null when it is running. */
  private spawnMacInstall(relaunch: boolean): void {
    if (this.macInstallBlocked()) return;
    const bundle = appBundleFromExe(app.getPath("exe")) as string;
    const newApp = this.readyApp as string;
    const trashDir = process.env.OPENSVN_UPDATE_TRASH || path.join(os.homedir(), ".Trash");
    const trashApp = path.join(trashDir, trashName(app.getVersion(), (n) => existsSync(path.join(trashDir, n))));
    const dir = path.dirname(newApp);
    const scriptPath = path.join(dir, "install.sh");
    const openArgs = app.commandLine.hasSwitch("user-data-dir") ? [`--user-data-dir=${app.getPath("userData")}`] : [];
    writeFileSync(scriptPath, buildInstallScript({ pid: process.pid, oldApp: bundle, newApp, trashApp, relaunch, openArgs, logFile: path.join(dir, "install.log") }));
    chmodSync(scriptPath, 0o700);
    const child = spawn("/bin/sh", [scriptPath], { detached: true, stdio: "ignore" });
    child.unref();
    this.installStarted = true;
  }

  // -- misc --

  skip(version: string): void {
    this.setPrefs({ update_skipped_version: version });
    if (this.state.kind === "available") this.set({ kind: "up-to-date", checkedAt: Date.now() });
  }

  openRelease(): void {
    void shell.openExternal(this.found?.htmlUrl || RELEASES_PAGE);
  }

  /** Older downloads in the temp folder are of no use. */
  private cleanOldDownloads(): void {
    const root = path.join(app.getPath("temp"), "opensvn-update");
    try {
      for (const name of readdirSync(root)) if (!isNewer(name, app.getVersion())) rmSync(path.join(root, name), { recursive: true, force: true });
    } catch {
      /* nothing there */
    }
  }
}

let updater: Updater | null = null;

export function initUpdater(deps: Deps): void {
  updater = new Updater(deps);
  const u = updater;
  const on = <T>(channel: string, fn: (...args: unknown[]) => T) => ipcMain.handle(channel, (_e, ...args) => fn(...args));
  on("update:get-state", () => u.snapshot());
  on("update:check", async () => {
    await u.check(false);
  });
  on("update:download", async () => {
    await u.startDownload();
  });
  on("update:cancel", () => u.cancel());
  on("update:install", () => u.install());
  on("update:skip", (version) => {
    if (typeof version === "string") u.skip(version);
  });
  on("update:open-release", () => u.openRelease());
  on("update:set-prefs", (patch) => u.setPrefs(patch && typeof patch === "object" ? (patch as Partial<UpdatePrefs>) : {}));
  u.start();
}

export function updaterRelabel(): void {
  updater?.relabel();
}

export function updaterWillQuit(): () => void {
  return updater?.onQuit() ?? (() => {});
}

export function updaterCancelInstall(): void {
  updater?.cancelInstall();
}
