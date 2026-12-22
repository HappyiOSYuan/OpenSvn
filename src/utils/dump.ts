// Shared text of export / import / test-run progress (dialogs and the status pod), and server time.
import type { Job } from "../stores/dump";
import { formatBytes } from "./format";
import { t } from "../i18n/core.ts";

export function jobPct(j: Job): number | null {
  // Of the range being exported: r100000 to r128400 starts at 0%, not at 78%.
  if (j.op === "dump") return j.total > 0 ? Math.max(0, Math.min(100, Math.floor(((j.revision - j.from + 1) / (j.total - j.from + 1)) * 100))) : null;
  return j.place === "local" && j.totalBytes > 0 ? Math.min(100, Math.floor((j.bytes / j.totalBytes) * 100)) : null;
}
export function jobText(j: Job): string {
  if (j.cancelling) return t("正在取消");
  if (j.op === "dump") return t("{revs}，已写入 {size}", { revs: `r${Math.max(j.revision, j.from)}${j.total ? ` / r${j.total}` : ""}`, size: formatBytes(j.bytes) });
  if (jobPct(j) === null) return t("当前版本 r{revision}", { revision: j.revision });
  return t("r{revision}，已读取 {size} / {size2}", { revision: j.revision, size: formatBytes(j.bytes), size2: formatBytes(j.totalBytes) });
}

/** `+0800` in seconds. */
export function offsetSecs(offset: string): number {
  const n = Number(offset.slice(1)) || 0;
  return (offset.startsWith("-") ? -1 : 1) * (Math.floor(n / 100) * 3600 + (n % 100) * 60);
}
const p2 = (n: number) => String(n).padStart(2, "0");
const DAY = 86400;
/** `今天 03:00` / `明天 03:00` / `12-18 03:00`, in the zone `off` seconds from UTC, relative to `now`. */
export function zoneTime(at: number, now: number, off: number): string {
  const d = new Date((at + off) * 1000);
  const gap = Math.floor((at + off) / DAY) - Math.floor((now + off) / DAY);
  const day = gap === 0 ? t("今天") : gap === 1 ? t("明天") : gap === -1 ? t("昨天") : `${p2(d.getUTCMonth() + 1)}-${p2(d.getUTCDate())}`;
  return `${day} ${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())}`;
}
export const localOffset = () => -new Date().getTimezoneOffset() * 60;
/** A server wall-clock `HH:MM` as this computer's time, with the day it moves to. */
export function localOfWall(time: string, serverOff: number): string {
  const [h, m] = time.split(":").map(Number);
  const min = h * 60 + m + (localOffset() - serverOff) / 60;
  const day = Math.floor(min / 1440);
  const rest = ((min % 1440) + 1440) % 1440;
  const at = `${p2(Math.floor(rest / 60))}:${p2(rest % 60)}`;
  return day > 0 ? t("次日 {time}", { time: at }) : day < 0 ? t("前一天 {time}", { time: at }) : at;
}
export function duration(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  return s < 60 ? t("{s} 秒", { s }) : s < 3600 ? t("{m} 分 {s} 秒", { m: Math.floor(s / 60), s: s % 60 }) : t("{h} 小时 {m} 分", { h: Math.floor(s / 3600), m: Math.floor((s % 3600) / 60) });
}
