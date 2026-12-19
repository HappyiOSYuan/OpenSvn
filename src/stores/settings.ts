import { defineStore } from "pinia";
import { ref } from "vue";
import { settingsGet, settingsSet } from "../api/svn";
import type { ThemeMode } from "../api/types";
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

export const useSettingsStore = defineStore("settings", () => {
  const theme = ref<ThemeMode>("system");
  /** Watch working copies and re-check only the files that changed (settings page, 通用). */
  const autoRefresh = ref(true);
  /** Hue per working copy path; kept in localStorage so a working copy keeps its color. */
  const hues = ref<Record<string, WcHue>>(loadHues());

  /** First candidate at least 24 degrees from every hue in use; when none is, the one farthest from its nearest neighbour. */
  function pickHue(used: number[]): number {
    const nearest = (c: number) => (used.length ? Math.min(...used.map((u) => hueGap(c, u))) : 360);
    const free = HUE_RING.find((c) => nearest(c) >= HUE_MIN_GAP);
    if (free !== undefined) return free;
    return HUE_RING.reduce((best, c) => (nearest(c) > nearest(best) ? c : best), HUE_RING[0]);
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

  async function toggleTheme() {
    const dark = document.documentElement.classList.contains("dark");
    await setTheme(dark ? "light" : "dark");
  }

  return { theme, autoRefresh, setAutoRefresh, load, setTheme, toggleTheme, hues, ensureHues, hueOf };
});
