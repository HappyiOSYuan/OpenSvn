// Shared text of export / import / test-run progress (dialogs and the status pod), and server time.
import type { Job } from "../stores/dump";
import { formatBytes } from "./format";

export function jobPct(j: Job): number | null {
  // Of the range being exported: r100000 to r128400 starts at 0%, not at 78%.
  if (j.op === "dump") return j.total > 0 ? Math.max(0, Math.min(100, Math.floor(((j.revision - j.from + 1) / (j.total - j.from + 1)) * 100))) : null;
  return j.place === "local" && j.totalBytes > 0 ? Math.min(100, Math.floor((j.bytes / j.totalBytes) * 100)) : null;
}
export function jobText(j: Job): string {
  if (j.cancelling) return "正在取消";
  if (j.op === "dump") return `r${Math.max(j.revision, j.from)}${j.total ? ` / r${j.total}` : ""}，已写入 ${formatBytes(j.bytes)}`;
  if (jobPct(j) === null) return `当前版本 r${j.revision}`;
  return `r${j.revision}，已读取 ${formatBytes(j.bytes)} / ${formatBytes(j.totalBytes)}`;
}

/** `+0800` in seconds. */
export function offsetSecs(offset: string): number {
  const n = Number(offset.slice(1)) || 0;
  return (offset.startsWith("-") ? -1 : 1) * (Math.floor(n / 100) * 3600 + (n % 100) * 60);
}
const p2 = (n: number) => String(n).padStart(2, "0");
const DAY = 86400;
/** `今天 03:00` / `明天 03:00` / `12-18 03:00`, in the zone `off` seconds from UTC, relative to `now`. */
export function zoneTime(t: number, now: number, off: number): string {
  const d = new Date((t + off) * 1000);
  const gap = Math.floor((t + off) / DAY) - Math.floor((now + off) / DAY);
  const day = gap === 0 ? "今天" : gap === 1 ? "明天" : gap === -1 ? "昨天" : `${p2(d.getUTCMonth() + 1)}-${p2(d.getUTCDate())}`;
  return `${day} ${p2(d.getUTCHours())}:${p2(d.getUTCMinutes())}`;
}
export const localOffset = () => -new Date().getTimezoneOffset() * 60;
/** A server wall-clock `HH:MM` as this computer's time, with the day it moves to. */
export function localOfWall(time: string, serverOff: number): string {
  const [h, m] = time.split(":").map(Number);
  const min = h * 60 + m + (localOffset() - serverOff) / 60;
  const day = Math.floor(min / 1440);
  const rest = ((min % 1440) + 1440) % 1440;
  return `${day > 0 ? "次日 " : day < 0 ? "前一天 " : ""}${p2(Math.floor(rest / 60))}:${p2(rest % 60)}`;
}
export function duration(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  return s < 60 ? `${s} 秒` : s < 3600 ? `${Math.floor(s / 60)} 分 ${s % 60} 秒` : `${Math.floor(s / 3600)} 小时 ${Math.floor((s % 3600) / 60)} 分`;
}
