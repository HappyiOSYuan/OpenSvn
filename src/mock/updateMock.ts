// Demo mode: a fake `window.opensvn.update`. `?update=<id>` (or an `au-<id>` scenario) starts in that state.
import { DEFAULT_UPDATE_PREFS, type UpdateBridge, type UpdatePrefs, type UpdateRelease, type UpdateSnapshot, type UpdateState } from "../api/updateTypes";

const NOTES = `## 新功能

- 有新版本时，侧栏底部会提示。启动时检查一次，之后每 6 小时检查一次
- 新版本在后台下载，下载好后点「重启以更新」就能装上；也可以等下次退出 OpenSvn 时自动安装
- 设置里新增「应用更新」：可以关掉自动检查，或改成只提醒、不自动下载

## 改进

- 历史页按作者筛选时，作者列表按最近提交时间排序
- 命令记录里的 \`svn update\` 会写出更新到的版本号

## 修复

- 检出很大的仓库时，进度偶尔停在 99% 不动
- Windows 上路径里有空格时，「在终端中打开」打不开
`;
const MB = 1024 * 1024;
const TARGET = "2.7.0";
const RELEASE_URL = "https://github.com/HappyiOSYuan/OpenSvn/releases/latest";

function release(win: boolean): UpdateRelease {
  return {
    version: TARGET,
    notes: NOTES,
    date: "2026-12-18T12:00:00Z",
    size: (win ? 86.7 : 98.4) * MB,
    assets: [
      { name: "OpenSvn-2.7.0-mac-arm64.dmg", size: 98.4 * MB },
      { name: "OpenSvn-2.7.0-mac-x64.dmg", size: 102.1 * MB },
      { name: "OpenSvn-2.7.0-win-x64.exe", size: 86.7 * MB },
    ],
  };
}

export interface AuInit {
  state: UpdateState;
  prefs?: Partial<UpdatePrefs>;
  win?: boolean;
  lastCheckError?: string;
}

const err = (extra: Partial<Extract<UpdateState, { kind: "error" }>> & { errorKind: Extract<UpdateState, { kind: "error" }>["errorKind"] }): UpdateState => ({ kind: "error", message: "", fallbackUrl: RELEASE_URL, version: TARGET, phase: "download", ...extra });
const avail: UpdateState = { kind: "available", version: TARGET, notes: NOTES, date: "2026-12-18T12:00:00Z", size: 98.4 * MB };
const dl: UpdateState = { kind: "downloading", version: TARGET, percent: 62, bytes: 61.0 * MB, total: 98.4 * MB, speed: 6.4 * MB };
const ready: UpdateState = { kind: "ready", version: TARGET };
const NOTIFY = { update_auto_download: false };

/** State of each board; the id is the scenario name without "au-" (and without -dark / -small). */
export function auInit(id: string | null): AuInit | null {
  if (!id) return null;
  const win = id.endsWith("-win");
  const base = win ? id.slice(0, -4) : id;
  const table: Record<string, AuInit> = {
    "side-idle": { state: { kind: "up-to-date", checkedAt: Date.now() } },
    "side-avail": { state: avail, prefs: NOTIFY },
    "side-dl": { state: dl },
    "side-ready": { state: ready },
    "side-ready-pod": { state: ready },
    "side-fail": { state: err({ errorKind: "network", bytes: 38.2 * MB }) },
    "pan-avail": { state: avail, prefs: NOTIFY },
    "pan-dl": { state: dl },
    "pan-ready": { state: ready },
    "fail-net": { state: err({ errorKind: "network", bytes: 38.2 * MB }) },
    "fail-sha": { state: err({ errorKind: "verify" }) },
    "fail-dmg": { state: err({ errorKind: "location", reason: "dmg", path: "/Volumes/OpenSvn 2.6.1/OpenSvn.app", message: "无法写入应用所在位置" }) },
    "fail-dir": { state: err({ errorKind: "location", reason: "dir", path: "/Users/Shared/工具/OpenSvn.app", message: "无法写入应用所在位置" }) },
    "fail-win": { state: err({ errorKind: "location", reason: "admin", path: "C:\\Program Files\\OpenSvn", message: "没有权限替换安装目录里的 OpenSvn" }), win: true },
    "busy-blocked": { state: ready },
    "busy-after": { state: ready },
    "set-idle": { state: { kind: "idle" } },
    "set-checking": { state: { kind: "idle" } },
    "set-latest": { state: { kind: "up-to-date", checkedAt: Date.now() } },
    "set-found": { state: dl },
    "set-found-notify": { state: avail, prefs: NOTIFY },
    "set-failed": { state: err({ errorKind: "network", phase: "check", version: undefined }), lastCheckError: "连不上 GitHub" },
    "set-off": { state: { kind: "idle" }, prefs: { update_auto_check: false } },
    "set-skipped": { state: { kind: "up-to-date", checkedAt: Date.now() }, prefs: { update_skipped_version: TARGET } },
  };
  const init = table[id] ?? table[base];
  if (!init) return null;
  return win ? { ...init, win: true } : init;
}

declare global {
  interface Window {
    __au?: (id: string) => void;
  }
}

/** Whether the demo has an svn operation running (set by the scenario; restart then answers busy). */
export const auDemo = { busy: false };

/**
 * `prompt` (`?prompt=1`): the new-version dialog may pop up, and the preferences survive a reload.
 * Without it the version counts as already announced, so the other scenarios are not covered by a dialog.
 */
export function createUpdateMock(current: string, init: AuInit | null, prompt = false): UpdateBridge {
  const listeners = new Set<(s: UpdateSnapshot) => void>();
  const KEY = "opensvn.mock.updatePrefs";
  const saved = prompt ? (JSON.parse(localStorage.getItem(KEY) ?? "{}") as Partial<UpdatePrefs>) : { update_prompted_version: TARGET };
  let prefs: UpdatePrefs = { ...DEFAULT_UPDATE_PREFS, ...init?.prefs, ...saved };
  const keep = () => {
    if (prompt) localStorage.setItem(KEY, JSON.stringify(prefs));
  };
  let state: UpdateState = init?.state ?? { kind: "idle" };
  const win = init?.win ?? false;
  const today = new Date();
  today.setHours(14, 32, 0, 0);
  let lastCheckedAt = init ? today.getTime() : 0;
  let timer: ReturnType<typeof setInterval> | null = null;

  const snap = (): UpdateSnapshot => ({
    state,
    prefs,
    current,
    enabled: true,
    lastCheckError: init?.lastCheckError ?? "",
    release: state.kind === "idle" || state.kind === "up-to-date" || state.kind === "checking" ? (init ? release(win) : null) : release(win),
    lastCheckedAt,
    platform: win ? "win" : "mac",
  });
  const emit = () => listeners.forEach((cb) => cb(snap()));
  const set = (s: UpdateState) => {
    state = s;
    emit();
  };
  const stop = () => {
    if (timer) clearInterval(timer);
    timer = null;
  };
  const total = (win ? 86.7 : 98.4) * MB;
  // The UI tests move the state along: `window.__au("pan-ready")`.
  window.__au = (id) => {
    const next = auInit(id);
    if (next) set(next.state);
  };

  function startDownload() {
    stop();
    let bytes = state.kind === "downloading" ? state.bytes : 0;
    timer = setInterval(() => {
      bytes = Math.min(total, bytes + 4.2 * MB);
      if (bytes >= total) {
        stop();
        set(ready);
      } else set({ kind: "downloading", version: TARGET, percent: (bytes / total) * 100, bytes, total, speed: 6.4 * MB });
    }, 250);
  }

  return {
    getState: async () => snap(),
    check: async () => {
      set({ kind: "checking" });
      await new Promise((r) => setTimeout(r, 700));
      lastCheckedAt = Date.now();
      if (prefs.update_skipped_version === TARGET) set({ kind: "up-to-date", checkedAt: lastCheckedAt });
      else {
        set(avail);
        if (prefs.update_auto_download) startDownload();
      }
    },
    download: async () => startDownload(),
    cancel: async () => {
      stop();
      set(avail);
    },
    install: async () => (auDemo.busy ? { ok: false, busy: true } : { ok: true }),
    skip: async (version) => {
      prefs = { ...prefs, update_skipped_version: version };
      keep();
      set({ kind: "up-to-date", checkedAt: Date.now() });
    },
    openRelease: async () => {},
    setPrefs: async (patch) => {
      prefs = { ...prefs, ...patch };
      keep();
      emit();
      return prefs;
    },
    onState: (cb) => {
      listeners.add(cb);
      return () => listeners.delete(cb);
    },
  };
}
