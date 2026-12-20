// Launch splash controller (markup and CSS live in index.html; the CSP forbids an inline script there).
// window.__osSplashDone() is called once the app shell is ready. Plays at least 1.8s (0.3s with reduced motion),
// then hands over in 280ms. Click / any key skips; after 15s it always hands over.
// Tests: add ?nosplash to the URL, or start the packaged app with OPENSVN_NO_SPLASH=1, and the splash never shows.
declare global {
  interface Window {
    __osSplashDone?: (opts?: { now?: boolean }) => void;
  }
}

const MIN_MS = 1800;
const MIN_MS_REDUCED = 300;
const CAP_MS = 15000;

const el = document.getElementById("os-splash");
if (el) {
  if (new URLSearchParams(location.search).has("nosplash") || import.meta.env.MODE === "mock") {
    el.remove();
    window.__osSplashDone = () => {};
  } else {
    let gone = false;
    const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
    const min = reduced ? MIN_MS_REDUCED : MIN_MS;
    const exit = () => {
      if (gone) return;
      gone = true;
      el.classList.add("os-exit");
      removeEventListener("keydown", exit, true);
      window.setTimeout(() => el.remove(), 320);
    };
    window.__osSplashDone = (opts) => {
      if (opts?.now) exit();
      else window.setTimeout(exit, Math.max(0, min - performance.now()));
    };
    el.addEventListener("pointerdown", exit);
    addEventListener("keydown", exit, true);
    window.setTimeout(exit, CAP_MS);
  }
}

export {};
