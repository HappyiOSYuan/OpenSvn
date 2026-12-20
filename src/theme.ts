import type { ThemeMode } from "./api/types";

let current: ThemeMode = "system";
let media: MediaQueryList | null = null;
let animTimer = 0;

function root() {
  return document.documentElement;
}

function apply() {
  const dark = current === "dark" || (current === "system" && !!media && media.matches);
  const el = root();
  if (el.classList.contains("dark") !== dark) {
    // Colors cross-fade over 300ms: tokens.css applies the transition while `theme-anim` is on.
    el.classList.add("theme-anim");
    window.clearTimeout(animTimer);
    animTimer = window.setTimeout(() => el.classList.remove("theme-anim"), 340);
  }
  el.classList.toggle("dark", dark);
  // The launch splash (index.html) follows these two classes once the theme is known.
  el.classList.toggle("light", !dark);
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
  return root().classList.contains("dark");
}

// ---- 实底回退（handoff 2.5 / 8）：一个根类 html.solid，原因集合里有任何一条就开 ----
const solidReasons = new Set<string>();

/** Turn one reason for the opaque fallback on or off (`transparency`, `gpu`, `slow-frames`, `battery`, ...). */
export function setSolidReason(reason: string, on: boolean) {
  if (on) solidReasons.add(reason);
  else solidReasons.delete(reason);
  root().classList.toggle("solid", solidReasons.size > 0);
}

/**
 * Sample frame times for 3 seconds after start; a median above 24ms means a weak machine,
 * so the glass turns opaque. Runs once, only in the first 30 seconds, and only while visible.
 */
function probeFrames() {
  if (document.hidden) return;
  const deltas: number[] = [];
  let last = 0;
  const t0 = performance.now();
  const tick = (now: number) => {
    if (document.hidden) return;
    if (last) deltas.push(now - last);
    last = now;
    if (now - t0 < 3000) {
      requestAnimationFrame(tick);
      return;
    }
    deltas.sort((a, b) => a - b);
    const median = deltas[Math.floor(deltas.length / 2)] ?? 0;
    if (median > 24) setSolidReason("slow-frames", true);
  };
  requestAnimationFrame(tick);
}

/** Read the system's reduced-transparency and reduced-motion switches and keep `html.solid` / `html.rm` in sync. */
export function initRenderPrefs() {
  const mock = import.meta.env.MODE === "mock";
  const query = mock ? new URLSearchParams(location.search) : null;

  const transparency = window.matchMedia("(prefers-reduced-transparency: reduce)");
  const syncT = () => setSolidReason("transparency", transparency.matches);
  transparency.addEventListener("change", syncT);
  syncT();
  if (query?.has("solid")) setSolidReason("url", true);

  const motion = window.matchMedia("(prefers-reduced-motion: reduce)");
  const syncM = () => root().classList.toggle("rm", motion.matches || !!query?.has("rm"));
  motion.addEventListener("change", syncM);
  syncM();

  // Mock screenshots must not depend on the machine's speed.
  if (!mock) window.setTimeout(probeFrames, 1200);
}
