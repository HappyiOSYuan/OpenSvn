// Translation core. The Chinese text is the key: in Chinese it is returned as it is (placeholders
// filled), in English it is looked up in src/locales/en/. No Vue and no electron here, and only
// erasable TypeScript: the page, electron/ and `node --test` all use this file. See docs/I18N.md.
import { en } from "../locales/en/index.ts";

export type Lang = "zh" | "en";
export type LangSetting = "system" | "zh" | "en";
export type Params = Record<string, string | number>;

/** `system` follows the system language: Chinese when it starts with "zh", English for everything else. */
export function resolveLang(setting: LangSetting, systemLocale: string): Lang {
  if (setting === "zh" || setting === "en") return setting;
  return /^zh/i.test(systemLocale) ? "zh" : "en";
}

export function isLangSetting(v: unknown): v is LangSetting {
  return v === "system" || v === "zh" || v === "en";
}

let lang: Lang = "zh";
/** Set by src/i18n/index.ts: lets Vue see that a translated string depends on the language. */
let track: () => void = () => {};
const listeners = new Set<(l: Lang) => void>();

export function getLang(): Lang {
  track();
  return lang;
}

export function setLang(next: Lang): void {
  if (next === lang) return;
  lang = next;
  for (const cb of listeners) cb(next);
}

export function onLangChange(cb: (l: Lang) => void): () => void {
  listeners.add(cb);
  return () => listeners.delete(cb);
}

export function setTracker(fn: () => void): void {
  track = fn;
}

/** `{name}` is a value; `{n|file|files}` picks a word by the value of `n` (1 takes the first). */
const HOLE = /\{([A-Za-z_]\w*)(?:\|([^{}|]*)\|([^{}|]*))?\}/g;

/** Fills the placeholders that have a value; the others stay as they are (`<T>` fills them with slots). */
export function fill(text: string, params?: Params): string {
  if (!params) return text;
  return text.replace(HOLE, (whole: string, name: string, one?: string, many?: string) => {
    if (!Object.prototype.hasOwnProperty.call(params, name)) return whole;
    if (one === undefined) return String(params[name]);
    return Number(params[name]) === 1 ? one : (many as string);
  });
}

/** Text that can be worked out again when the language changes: a plain string (stays as it is), or a function. */
export type LiveText = string | (() => string);

/** The text in the current language. A plain string stays unchanged; a function tracks the language and is called now. */
export function readText(src: LiveText): string {
  if (typeof src !== "function") return src;
  track();
  return src();
}

/**
 * `t("已选 {n} 个", { n })`. `ctx` tells two uses of one Chinese text apart: `t("关", { ctx: "switch" })`
 * is looked up as `关##switch` and shows as `关` in Chinese. A text without a translation shows in Chinese.
 */
export function t(key: string, params?: Params): string {
  track();
  const ctx = params?.ctx;
  const found = lang === "en" ? en[ctx === undefined ? key : `${key}##${ctx}`] : undefined;
  return fill(found ?? key, params);
}
