/** Dates from svn are ISO strings (UTC with `Z`); shown in local time. */
function parse(iso: string | null | undefined): Date | null {
  if (!iso) return null;
  const d = new Date(iso);
  return Number.isNaN(d.getTime()) ? null : d;
}
const p2 = (n: number) => String(n).padStart(2, "0");

/** 12-15 14:20 */
export function shortDateTime(iso: string | null | undefined): string {
  const d = parse(iso);
  return d ? `${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${p2(d.getHours())}:${p2(d.getMinutes())}` : "";
}
/** 2026-12-15 14:20 */
export function fullDateTime(iso: string | null | undefined): string {
  const d = parse(iso);
  return d ? `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${p2(d.getHours())}:${p2(d.getMinutes())}` : "";
}
/** 今天 18:40 / 昨天 18:40 / 12月15日 19:30 / 2025年12月15日 19:30 */
export function relativeDateTime(iso: string | null | undefined, now: Date = new Date()): string {
  const d = parse(iso);
  if (!d) return "";
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(now) - day(d)) / 86_400_000);
  const hm = `${p2(d.getHours())}:${p2(d.getMinutes())}`;
  if (diff === 0) return `今天 ${hm}`;
  if (diff === 1) return `昨天 ${hm}`;
  const md = `${d.getMonth() + 1}月${d.getDate()}日`;
  return `${d.getFullYear() === now.getFullYear() ? "" : `${d.getFullYear()}年`}${md} ${hm}`;
}
/** 11-28 */
export function shortDate(iso: string | null | undefined): string {
  const d = parse(iso);
  return d ? `${p2(d.getMonth() + 1)}-${p2(d.getDate())}` : "";
}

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

const TONES = ["blue", "violet", "green", "amber"] as const;
const toneOf = new Map<string, (typeof TONES)[number]>();
/** Authors get pill colors in the order they first show up, so neighbors differ and a name keeps its color. */
export function authorTone(author: string | null | undefined): (typeof TONES)[number] {
  const key = author ?? "";
  let tone = toneOf.get(key);
  if (!tone) {
    tone = TONES[toneOf.size % TONES.length];
    toneOf.set(key, tone);
  }
  return tone;
}
