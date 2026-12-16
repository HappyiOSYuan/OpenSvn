import type { ThemeMode } from "./api/types";

let current: ThemeMode = "system";
let media: MediaQueryList | null = null;

function apply() {
  const dark = current === "dark" || (current === "system" && !!media && media.matches);
  document.documentElement.classList.toggle("dark", dark);
}

/** Apply a theme mode to <html>. `system` follows prefers-color-scheme live. */
export function applyTheme(mode: ThemeMode) {
  current = mode;
  if (!media) {
    media = window.matchMedia("(prefers-color-scheme: dark)");
    media.addEventListener("change", apply);
  }
  apply();
}

export function isDark(): boolean {
  return document.documentElement.classList.contains("dark");
}
