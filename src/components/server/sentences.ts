import { getLang } from "../../i18n";

/** Whole sentences one after another: English needs a space between them, Chinese does not. */
export const sentences = (...parts: string[]): string => parts.filter(Boolean).join(getLang() === "en" ? " " : "");
