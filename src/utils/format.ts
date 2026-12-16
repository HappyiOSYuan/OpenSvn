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
