// The page side of i18n: makes `t()` reactive and follows the language of the main process
// (or of the demo). Import `t` from here in the page; electron/ imports core.ts.
import { ref } from "vue";
import { getLang, onLangChange, readText, setLang, setTracker, t, type LangSetting } from "./core.ts";
import type { LangState } from "../api/langTypes";

export { t, getLang, readText };
export type { Lang, LangSetting, LiveText } from "./core.ts";
export * from "./format.ts";

const version = ref(0);
setTracker(() => void version.value);
onLangChange(() => {
  version.value++;
  applyHtmlLang();
});

/** What the settings page shows as chosen. */
export const langSetting = ref<LangSetting>("system");

function applyHtmlLang() {
  if (typeof document === "undefined") return;
  const lang = getLang();
  document.documentElement.lang = lang === "en" ? "en" : "zh-CN";
  // The launch splash (index.html) shows its tagline once this is known.
  document.documentElement.dataset.uiLang = lang;
}

function apply(s: LangState) {
  langSetting.value = s.setting;
  setLang(s.lang);
}

let off: (() => void) | null = null;

/** Takes the language from the bridge (known synchronously). main.ts calls it again once the demo bridge is installed. */
export function initLang() {
  const bridge = typeof window === "undefined" ? undefined : window.opensvn?.lang;
  if (bridge && !off) {
    apply(bridge.initial);
    off = bridge.onState(apply);
  }
  applyHtmlLang();
}

export async function setLangSetting(setting: LangSetting) {
  langSetting.value = setting;
  const next = await window.opensvn?.lang?.set(setting);
  if (next) apply(next);
}

initLang();
