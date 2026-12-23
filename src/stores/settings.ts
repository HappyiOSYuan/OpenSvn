import { defineStore } from "pinia";
import { ref } from "vue";
import { settingsGet, settingsSet } from "../api/svn";
import type { DiffOptions, ExtToolsSettings, TerminalId, ThemeMode } from "../api/types";
import { applyTheme } from "../theme";

const THEME_KEY = "opensvn.theme";
const HUE_KEY = "opensvn.wcHues";
/** Seed hues handed out to working copies in order; they keep clear of the semantic colors (red 15-45, amber 55-95, green 135-165). */
const HUE_RING = [258, 196, 300, 222, 330, 176, 280, 240];
const HUE_MIN_GAP = 24;

/** The two numbers that tint the whole window for one working copy (handoff 2.2). */
export interface WcHue {
  h: number;
  /** 1 for trunk and branches, 0.28 for tags (a read-only snapshot looks muted). */
  sc: number;
}

const hueGap = (a: number, b: number) => {
  const d = Math.abs(a - b) % 360;
  return Math.min(d, 360 - d);
};

function loadHues(): Record<string, WcHue> {
  try {
    return JSON.parse(localStorage.getItem(HUE_KEY) ?? "{}") as Record<string, WcHue>;
  } catch {
    return {};
  }
}

const INVISIBLE_KEY = "opensvn.showInvisible";
const NO_TOOLS: ExtToolsSettings = { diff_tool: "none", merge_tool: "same", custom_diff: "", custom_merge: "" };

export const useSettingsStore = defineStore("settings", () => {
  const theme = ref<ThemeMode>("system");
  /** The diff view's switches (全局，下次打开还在)。 */
  const diffOptions = ref<DiffOptions>({ ignore_space: false, ignore_eol: false });
  /** 显示不可见字符：只影响显示，不进后端设置。 */
  const showInvisible = ref(localStorage.getItem(INVISIBLE_KEY) === "1");
  const extTools = ref<ExtToolsSettings>({ ...NO_TOOLS });
  /** The terminal "在终端中打开" uses; null is the platform default. */
  const terminalApp = ref<TerminalId | null>(null);
  /** How long the command log keeps records without a note. */
  const cmdlogDays = ref<7 | 30 | 90>(30);
  /** Watch working copies and re-check only the files that changed (settings page, 通用). */
  const autoRefresh = ref(true);
  /** Look for files both sides changed before "更新" and show the preview (settings page, 更新). */
  const updatePreflight = ref(true);
  /** Hue per working copy path; kept in localStorage so a working copy keeps its color. */
  const hues = ref<Record<string, WcHue>>(loadHues());

  /** First candidate at least 24 degrees from every hue in use; when none is, the one farthest from its nearest neighbour. */
  function pickHue(used: number[]): number {
    const nearest = (c: number) => (used.length ? Math.min(...used.map((u) => hueGap(c, u))) : 360);
    const free = HUE_RING.find((c) => nearest(c) >= HUE_MIN_GAP);
    if (free !== undefined) return free;
    return HUE_RING.reduce((best, c) => (nearest(c) > nearest(best) ? c : best), HUE_RING[0]);
  }

  function setHue(key: string, hue: WcHue) {
    hues.value = { ...hues.value, [key]: hue };
    localStorage.setItem(HUE_KEY, JSON.stringify(hues.value));
  }

  /** Give every working copy in the list a hue (list order = assignment order). New ones get the next free hue. */
  function ensureHues(list: { path: string; url: string | null; branch: string | null }[]) {
    let changed = false;
    for (const w of list) {
      const tag = /(^|\/)tags\//.test(`${w.branch ?? ""}`) || /\/tags\//.test(`${w.url ?? ""}`);
      const sc = tag ? 0.28 : 1;
      const cur = hues.value[w.path];
      if (!cur) {
        hues.value[w.path] = { h: pickHue(Object.values(hues.value).map((x) => x.h)), sc };
        changed = true;
      } else if (cur.sc !== sc) {
        hues.value[w.path] = { ...cur, sc };
        changed = true;
      }
    }
    if (changed) localStorage.setItem(HUE_KEY, JSON.stringify(hues.value));
  }
  /** A hue for something that is not a working copy (a repository bookmark): the next free one, kept like the others. */
  function ensureHueFor(key: string) {
    if (hues.value[key]) return;
    hues.value[key] = { h: pickHue(Object.values(hues.value).map((x) => x.h)), sc: 1 };
    localStorage.setItem(HUE_KEY, JSON.stringify(hues.value));
  }
  const hueOf = (path: string | null | undefined): WcHue => (path && hues.value[path]) || { h: 258, sc: 1 };

  async function load() {
    // Backend is the source of truth; localStorage only covers the first paint / missing backend.
    const cached = localStorage.getItem(THEME_KEY) as ThemeMode | null;
    if (cached) theme.value = cached;
    applyTheme(theme.value);
    try {
      const s = await settingsGet();
      theme.value = s.theme;
      localStorage.setItem(THEME_KEY, s.theme);
      autoRefresh.value = s.auto_refresh !== false;
      updatePreflight.value = s.update_preflight !== false;
      if (s.diff_options) diffOptions.value = { ignore_space: !!s.diff_options.ignore_space, ignore_eol: !!s.diff_options.ignore_eol };
      if (s.ext_tools) extTools.value = { ...NO_TOOLS, ...s.ext_tools };
      terminalApp.value = s.terminal_app ?? null;
      if (s.cmdlog_retention_days) cmdlogDays.value = s.cmdlog_retention_days;
    } catch {
      /* backend without settings_get yet: keep cached / default */
    }
    applyTheme(theme.value);
  }

  async function setTheme(mode: ThemeMode) {
    theme.value = mode;
    localStorage.setItem(THEME_KEY, mode);
    applyTheme(mode);
    try {
      await settingsSet({ theme: mode });
    } catch {
      /* keep local choice */
    }
  }

  async function setAutoRefresh(on: boolean) {
    autoRefresh.value = on;
    try {
      await settingsSet({ auto_refresh: on });
    } catch {
      /* keep local choice */
    }
  }

  async function setUpdatePreflight(on: boolean) {
    updatePreflight.value = on;
    try {
      await settingsSet({ update_preflight: on });
    } catch {
      /* keep local choice */
    }
  }

  async function setDiffOptions(o: Partial<DiffOptions>) {
    diffOptions.value = { ...diffOptions.value, ...o };
    try {
      await settingsSet({ diff_options: { ...diffOptions.value } });
    } catch {
      /* keep local choice */
    }
  }
  function setShowInvisible(on: boolean) {
    showInvisible.value = on;
    localStorage.setItem(INVISIBLE_KEY, on ? "1" : "0");
  }
  async function setExtTools(o: Partial<ExtToolsSettings>) {
    extTools.value = { ...extTools.value, ...o };
    try {
      await settingsSet({ ext_tools: { ...extTools.value } });
    } catch {
      /* keep local choice */
    }
  }
  async function setCmdlogDays(d: 7 | 30 | 90) {
    cmdlogDays.value = d;
    try {
      await settingsSet({ cmdlog_retention_days: d });
    } catch {
      /* keep local choice */
    }
  }
  /** Any switch of the diff view is on (the options button shows a dot). */
  const diffAltered = () => diffOptions.value.ignore_space || diffOptions.value.ignore_eol || showInvisible.value;

  async function toggleTheme() {
    const dark = document.documentElement.classList.contains("dark");
    await setTheme(dark ? "light" : "dark");
  }

  return { theme, autoRefresh, setAutoRefresh, updatePreflight, setUpdatePreflight, diffOptions, showInvisible, extTools, terminalApp, cmdlogDays, setCmdlogDays, setDiffOptions, setShowInvisible, setExtTools, diffAltered, load, setTheme, toggleTheme, hues, ensureHues, setHue, ensureHueFor, hueOf };
});
