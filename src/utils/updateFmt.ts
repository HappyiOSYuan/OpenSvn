/** 98.4 MB */
export function fmtMb(bytes: number): string {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} KB`;
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

/** 12 月 18 日发布 (local time); "" when the date is unknown. */
export function fmtReleaseDate(iso: string): string {
  const d = new Date(iso);
  if (!iso || Number.isNaN(d.getTime())) return "";
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日发布`;
}

/** 刚刚 / 今天 14:32 / 昨天 14:32 / 12 月 16 日; "" when never. */
export function fmtLastCheck(ms: number, now: number = Date.now()): string {
  if (!ms) return "";
  if (now - ms < 60_000) return "刚刚";
  const d = new Date(ms);
  const t = new Date(now);
  const hm = `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(t) - day(d)) / 86_400_000);
  if (diff === 0) return `今天 ${hm}`;
  if (diff === 1) return `昨天 ${hm}`;
  return `${d.getMonth() + 1} 月 ${d.getDate()} 日`;
}
