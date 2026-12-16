import { defineStore } from "pinia";
import { ref } from "vue";
import { settingsGet, settingsSet } from "../api/svn";
import type { ThemeMode } from "../api/types";
import { applyTheme } from "../theme";

const THEME_KEY = "opensvn.theme";

export const useSettingsStore = defineStore("settings", () => {
  const theme = ref<ThemeMode>("system");

  async function load() {
    // Backend is the source of truth; localStorage only covers the first paint / missing backend.
    const cached = localStorage.getItem(THEME_KEY) as ThemeMode | null;
    if (cached) theme.value = cached;
    applyTheme(theme.value);
    try {
      const s = await settingsGet();
      theme.value = s.theme;
      localStorage.setItem(THEME_KEY, s.theme);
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

  async function toggleTheme() {
    const dark = document.documentElement.classList.contains("dark");
    await setTheme(dark ? "light" : "dark");
  }

  return { theme, load, setTheme, toggleTheme };
});
