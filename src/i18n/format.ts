// Dates, relative times, numbers, sizes and lists in the current language. Sorting does not follow
// the language (the collators stay as they are). Only erasable TypeScript, like core.ts.
import { getLang, t } from "../i18n/core.ts";

/** Dates from svn are ISO strings (UTC with `Z`); shown in local time. */
function parse(iso: string | null | undefined): Date | null {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d;
}
const p2 = (n: number) => String(n).padStart(2, "0");
/** 14:05 */
export const clockTime = (d: Date) => `${p2(d.getHours())}:${p2(d.getMinutes())}`;
const startOfDay = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
/** Calendar days from `d` to `now` (0 = same day). */
export const daysAgo = (d: Date, now: Date) => Math.round((startOfDay(now) - startOfDay(d)) / 86_400_000);

const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/** 12月15日 / Dec 15; with another year than `now`: 2025年12月15日 / Dec 15, 2025 */
export function monthDay(d: Date, now: Date = d): string {
  const other = d.getFullYear() !== now.getFullYear();
  if (getLang() === "en") return `${MONTHS[d.getMonth()]} ${d.getDate()}${other ? `, ${d.getFullYear()}` : ""}`;
  return `${other ? `${d.getFullYear()}年` : ""}${d.getMonth() + 1}月${d.getDate()}日`; // i18n-ignore: the Chinese date form, chosen by language
}
/** 12 月 15 日 / Dec 15 (with a space around the numbers, as the update pages write it). */
function monthDaySpaced(d: Date): string {
  if (getLang() === "en") return `${MONTHS[d.getMonth()]} ${d.getDate()}`;
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`; // i18n-ignore: the Chinese date form, chosen by language
}

/** 12-15 14:20 */
export function shortDateTime(iso: string | null | undefined): string {
  const d = parse(iso);
  return d ? `${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${clockTime(d)}` : "";
}
/** 2026-12-15 14:20 */
export function fullDateTime(iso: string | null | undefined): string {
  const d = parse(iso);
  return d ? `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${clockTime(d)}` : "";
}
/** 今天 18:40 / 昨天 18:40 / 12月15日 19:30 / 2025年12月15日 19:30 */
export function relativeDateTime(iso: string | null | undefined, now: Date = new Date()): string {
  const d = parse(iso);
  if (!d) return "";
  const diff = daysAgo(d, now);
  const time = clockTime(d);
  if (diff === 0) return t("今天 {time}", { time });
  if (diff === 1) return t("昨天 {time}", { time });
  return `${monthDay(d, now)}${getLang() === "en" ? "," : ""} ${time}`;
}
/** 今天 / 昨天 / 12月16日 */
export function dayLabel(ts: number, now: number = Date.now()): string {
  const d = new Date(ts);
  const diff = daysAgo(d, new Date(now));
  if (diff <= 0) return t("今天");
  if (diff === 1) return t("昨天");
  return monthDay(d);
}
/** 12 月 18 日发布 (local time); "" when the date is unknown. */
export function fmtReleaseDate(iso: string): string {
  const d = parse(iso);
  return d ? t("{date}发布", { date: monthDaySpaced(d) }) : "";
}
/** 刚刚 / 今天 14:32 / 昨天 14:32 / 12 月 16 日; "" when never. */
export function fmtLastCheck(ms: number, now: number = Date.now()): string {
  if (!ms) return "";
  if (now - ms < 60_000) return t("刚刚");
  const d = new Date(ms);
  const diff = daysAgo(d, new Date(now));
  if (diff === 0) return t("今天 {time}", { time: clockTime(d) });
  if (diff === 1) return t("昨天 {time}", { time: clockTime(d) });
  return monthDaySpaced(d);
}
/** "3 分钟前" */
export function agoText(iso: string | null | undefined, now = Date.now()): string {
  const d = parse(iso);
  if (!d) return "";
  const s = Math.max(0, Math.round((now - d.getTime()) / 1000));
  if (s < 60) return t("刚刚");
  if (s < 3600) return t("{n} 分钟前", { n: Math.round(s / 60) });
  if (s < 86400) return t("{n} 小时前", { n: Math.round(s / 3600) });
  return t("{n} 天前", { n: Math.round(s / 86400) });
}

/** A count for display: English groups thousands, Chinese is written as before. */
export const num = (n: number): string => (getLang() === "en" ? n.toLocaleString("en-US") : String(n));

/** 甲、乙、丙 / a, b, c */
export const listText = (items: readonly string[]): string => items.join(getLang() === "en" ? ", " : "、"); // i18n-ignore: the Chinese list mark, chosen by language
/** Clauses of one sentence: 修改 2，新增 1 / 2 modified, 1 added */
export const clauses = (items: readonly string[]): string => items.join(getLang() === "en" ? ", " : "，"); // i18n-ignore: the Chinese separator, chosen by language

export function formatSize(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

/** Server pages: 2.4 GB / 86 MB / 4.2 MB / 310 KB, the unit follows the size. */
export function formatBytes(bytes: number): string {
  const GB = 1024 ** 3;
  const MB = 1024 ** 2;
  if (bytes >= GB) return `${(bytes / GB).toFixed(1)} GB`;
  if (bytes >= 10 * MB) return `${Math.round(bytes / MB)} MB`;
  if (bytes >= MB) return `${(bytes / MB).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}
