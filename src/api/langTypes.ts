import type { Lang, LangSetting } from "../i18n/core.ts";

/** The language setting and what it comes to. */
export interface LangState {
  setting: LangSetting;
  lang: Lang;
}

export interface LangBridge {
  /** Known before the page's first script runs. */
  initial: LangState;
  set(setting: LangSetting): Promise<LangState>;
  onState(cb: (state: LangState) => void): () => void;
}
