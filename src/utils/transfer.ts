import { t } from "../i18n/core.ts";
// Number and text formats of the transfer progress (handoff section 6).

const KB = 1024;
const MB = 1024 * 1024;

/** One size: "48 KB", "1.8 MB", "0 KB". */
export function fmtBytes(b: number): string {
  if (b >= 1000 * KB) return (b / MB).toFixed(1) + " MB";
  if (b >= KB) return Math.round(b / KB) + " KB";
  return b ? b + " B" : "0 KB";
}

/** "done / total" in one unit: "2.2 / 6.5 MB", "812 / 2,310 KB"; 100 MB and more are whole numbers. */
export function fmtPair(done: number, total: number): string {
  const mb = total >= 1000 * KB;
  const m = (b: number) => (b >= 100 * MB ? Math.round(b / MB).toLocaleString("en-US") : (b / MB).toFixed(1));
  const d = mb ? m(done) : Math.round(done / KB).toLocaleString("en-US");
  const item = mb ? m(total) : Math.round(total / KB).toLocaleString("en-US");
  return `${d} / ${item} ${mb ? "MB" : "KB"}`;
}

/** The total half of {@link fmtPair}: "6.5 MB". */
export function fmtTotal(total: number): string {
  return fmtPair(total, total).split(" / ")[1];
}

export function fmtSpeed(b: number): string {
  return b >= 1000 * KB ? (b / MB).toFixed(1) + " MB/s" : Math.max(1, Math.round(b / KB)) + " KB/s";
}

/** Time left: "即将完成", "剩余约 4 秒", "剩余约 3 分钟", "剩余约 1 小时 20 分"; null while it cannot be told. */
export function fmtLeft(sec: number | null, bare = false): string {
  if (sec === null || !isFinite(sec) || sec < 0) return t("正在估算");
  if (sec < 1.5) return t("即将完成");
  // `bare`: for a place that already has a 剩余 label.
  if (sec < 60) return bare ? t("约 {n} 秒", { n: Math.ceil(sec) }) : t("剩余约 {n} 秒", { n: Math.ceil(sec) });
  if (sec < 3600) return bare ? t("约 {n} 分钟", { n: Math.round(sec / 60) }) : t("剩余约 {n} 分钟", { n: Math.round(sec / 60) });
  const h = Math.floor(sec / 3600);
  const m = Math.round((sec % 3600) / 60);
  return bare ? t("约 {h} 小时 {m} 分", { h, m }) : t("剩余约 {h} 小时 {m} 分", { h, m });
}

/** "7 秒", "1 分 12 秒". */
export function fmtDur(sec: number): string {
  return sec < 60 ? t("{n} 秒", { n: Math.max(1, Math.round(sec)) }) : t("{m} 分 {s} 秒", { m: Math.floor(sec / 60), s: Math.round(sec % 60) });
}

/** Middle ellipsis that keeps the start and the extension. */
export function midTrunc(s: string, n: number): string {
  if (s.length <= n) return s;
  const k = Math.floor((n - 1) / 2);
  return s.slice(0, k + 2) + "…" + s.slice(s.length - (n - k - 3));
}

export const num = (n: number) => n.toLocaleString("en-US");

/** Path order of svn's tree walk: by segment, a folder before what is in it. */
export function treeCompare(a: string, b: string): number {
  const x = a.split("/");
  const y = b.split("/");
  for (let i = 0; i < Math.min(x.length, y.length); i++) {
    if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  }
  return x.length - y.length;
}
