// Demo mode: a fake `window.opensvn.lang`. `?lang=en|zh|system` picks the setting, `?sys=en-US` the
// system language. A choice made in the settings is kept and wins over `?lang`.
import type { LangBridge, LangState } from "../api/langTypes";
import { isLangSetting, resolveLang, type LangSetting } from "../i18n/core";

const KEY = "opensvn.mockLang";

export function createLangMock(params: URLSearchParams): LangBridge {
  const system = params.get("sys") ?? "zh-CN";
  const stored = localStorage.getItem(KEY) ?? params.get("lang");
  let setting: LangSetting = isLangSetting(stored) ? stored : "system";
  const followers = new Set<(s: LangState) => void>();
  const state = (): LangState => ({ setting, lang: resolveLang(setting, system) });
  return {
    initial: state(),
    set: async (next) => {
      setting = next;
      localStorage.setItem(KEY, next);
      for (const cb of followers) cb(state());
      return state();
    },
    onState: (cb) => {
      followers.add(cb);
      return () => followers.delete(cb);
    },
  };
}
